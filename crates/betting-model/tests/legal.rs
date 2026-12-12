//! Legal-action generation: hand-computed scenarios, then a fuzz test that every offered action is
//! accepted by the rules engine.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{legal_actions, BettingConfig, SizeSpec};
use cards::{Card, Deck};
use engine_core::EngineRng;
use poker_core::{Action, BettingState, Phase, Position, Street};
use Action::{Bet, Call, Check, Fold, Raise};

fn hu_cfg(limp: bool) -> BettingConfig {
    BettingConfig {
        sizes: vec![
            vec![SizeSpec::Multiple(2.5)],
            vec![SizeSpec::Multiple(3.0)],
            vec![SizeSpec::Multiple(2.2)],
        ],
        max_aggressions: 4,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: limp,
    }
}

fn hu(stacks: [u64; 2]) -> BettingState {
    BettingState::new_preflop(&stacks, 500, 1000).unwrap()
}

#[test]
fn heads_up_open_with_and_without_limping() {
    let s = hu([100_000, 100_000]);
    assert_eq!(
        legal_actions(&s, &hu_cfg(true)).unwrap(),
        vec![Fold, Call, Raise(2500)]
    );
    assert_eq!(
        legal_actions(&s, &hu_cfg(false)).unwrap(),
        vec![Fold, Raise(2500)]
    );
}

#[test]
fn sizes_follow_the_aggression_depth() {
    let cfg = hu_cfg(true);
    let mut s = hu([100_000, 100_000]);
    s.apply(Raise(2500)).unwrap();
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(7500)]
    ); // 3x the open
    s.apply(Raise(7500)).unwrap();
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(16_500)]
    ); // 2.2x
    s.apply(Raise(16_500)).unwrap();
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(36_300)]
    ); // level saturates
    s.apply(Raise(36_300)).unwrap();
    // Four aggressions made: only fold or call remain.
    assert_eq!(s.aggressions(), 4);
    assert_eq!(legal_actions(&s, &cfg).unwrap(), vec![Fold, Call]);
}

#[test]
fn the_big_blind_keeps_the_check_option_after_a_limp() {
    let mut s = hu([100_000, 100_000]);
    s.apply(Call).unwrap();
    assert_eq!(
        legal_actions(&s, &hu_cfg(false)).unwrap(),
        vec![Check, Raise(2500)]
    );
}

#[test]
fn max_aggressions_caps_raising() {
    let mut cfg = hu_cfg(true);
    cfg.max_aggressions = 1;
    let mut s = hu([100_000, 100_000]);
    s.apply(Raise(2500)).unwrap();
    assert_eq!(legal_actions(&s, &cfg).unwrap(), vec![Fold, Call]);
}

#[test]
fn undersized_options_become_the_minimum_raise() {
    let mut cfg = hu_cfg(true);
    cfg.sizes = vec![vec![SizeSpec::Multiple(1.2)]];
    let s = hu([100_000, 100_000]);
    // Current bet 1000 and last raise 1000: the minimum raise is to 2000.
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(2000)]
    );
}

#[test]
fn oversized_options_and_the_stack_fraction_rule_become_all_in() {
    let mut cfg = hu_cfg(true);
    cfg.sizes = vec![vec![SizeSpec::Absolute(5000)]];
    let s = hu([3000, 100_000]); // the button has 3000 in total
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(3000)]
    );

    let mut cfg = hu_cfg(true);
    cfg.all_in_stack_fraction = Some(0.02); // 2500 is 2.5% of 100,000
    let s = hu([100_000, 100_000]);
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(100_000)]
    );
    cfg.all_in_stack_fraction = Some(0.03);
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(2500)]
    );
}

#[test]
fn always_all_in_adds_the_jam_and_duplicates_merge() {
    let mut cfg = hu_cfg(true);
    cfg.always_all_in = true;
    let s = hu([100_000, 100_000]);
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(2500), Raise(100_000)]
    );

    let mut cfg = hu_cfg(true);
    cfg.sizes = vec![vec![
        SizeSpec::Multiple(2.5),
        SizeSpec::Absolute(2500),
        SizeSpec::AllIn,
        SizeSpec::AllIn,
    ]];
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(2500), Raise(100_000)]
    );
}

#[test]
fn a_player_who_cannot_cover_the_bet_may_only_fold_or_call() {
    let mut s = hu([100_000, 1500]); // the big blind has 500 left behind its blind
    s.apply(Raise(3000)).unwrap();
    assert_eq!(legal_actions(&s, &hu_cfg(true)).unwrap(), vec![Fold, Call]);
}

#[test]
fn postflop_pot_fractions() {
    let cfg = BettingConfig {
        sizes: vec![
            vec![SizeSpec::PotFraction(0.5), SizeSpec::PotFraction(0.75)],
            vec![SizeSpec::PotFraction(1.0)],
        ],
        max_aggressions: 3,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: true,
    };
    let board: Vec<Card> = ["As", "Kd", "7h"]
        .iter()
        .map(|c| c.parse().unwrap())
        .collect();
    let mut s = BettingState::new_postflop(
        Street::Flop,
        &board,
        6000,
        &[(Position::Bb, 97_000), (Position::Btn, 97_000)],
        1000,
    )
    .unwrap();
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Check, Bet(3000), Bet(4500)]
    );
    s.apply(Bet(3000)).unwrap();
    // Pot after calling is 6000 + 3000 + 3000 = 12,000, so a pot-sized raise goes to 3000 + 12,000.
    assert_eq!(
        legal_actions(&s, &cfg).unwrap(),
        vec![Fold, Call, Raise(15_000)]
    );
}

#[test]
fn no_decision_pending_is_an_error() {
    let mut s = hu([100_000, 100_000]);
    s.apply(Fold).unwrap();
    assert!(legal_actions(&s, &hu_cfg(true)).is_err());
}

// ---- fuzz --------------------------------------------------------------------------------------

fn random_spec(rng: &mut EngineRng) -> SizeSpec {
    let x = 0.1 + rng.next_f64() * 3.0;
    match rng.below(4) {
        0 => SizeSpec::PotFraction(x),
        1 => SizeSpec::Multiple(x + 1.0),
        2 => SizeSpec::Absolute(1 + rng.below(80_000)),
        _ => SizeSpec::AllIn,
    }
}

fn random_config(rng: &mut EngineRng) -> BettingConfig {
    let levels = 1 + rng.below(3) as usize;
    let sizes = (0..levels)
        .map(|_| (0..1 + rng.below(3)).map(|_| random_spec(rng)).collect())
        .collect();
    BettingConfig {
        sizes,
        max_aggressions: 1 + rng.below(5) as u32,
        always_all_in: rng.below(2) == 0,
        all_in_stack_fraction: if rng.below(2) == 0 {
            Some(0.2 + rng.next_f64() * 0.8)
        } else {
            None
        },
        allow_open_limp: rng.below(2) == 0,
    }
}

#[test]
fn every_offered_action_is_accepted_by_the_rules_engine() {
    let mut rng = EngineRng::stream(404, "legal-fuzz");
    let mut decisions = 0u64;
    for _ in 0..1500 {
        let cfg = random_config(&mut rng);
        cfg.validate().unwrap();
        let n = 2 + rng.below(5) as usize;
        let stacks: Vec<u64> = (0..n).map(|_| 1000 + rng.below(150_000)).collect();
        let ante = if rng.below(3) == 0 { rng.below(200) } else { 0 };
        let mut s = BettingState::new_preflop_with_ante(&stacks, 500, 1000, ante).unwrap();
        let mut deck = Deck::new();
        deck.shuffle(&mut rng);
        for _ in 0..400 {
            match s.phase() {
                Phase::Betting => {
                    let actions = legal_actions(&s, &cfg).unwrap();
                    assert!(!actions.is_empty());
                    let to_call = s.to_call();
                    assert_eq!(actions.contains(&Check), to_call == 0);
                    assert_eq!(actions.contains(&Fold), to_call > 0);
                    let amounts: Vec<u64> = actions
                        .iter()
                        .filter_map(|a| match a {
                            Bet(x) | Raise(x) => Some(*x),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        amounts.windows(2).all(|w| w[0] < w[1]),
                        "sorted and unique: {actions:?}"
                    );
                    for &a in &actions {
                        let mut copy = s.clone();
                        copy.apply(a)
                            .unwrap_or_else(|e| panic!("{a:?} rejected: {e}"));
                        decisions += 1;
                    }
                    let pick = actions[rng.below(actions.len() as u64) as usize];
                    s.apply(pick).unwrap();
                }
                Phase::AwaitingBoard(street) => {
                    let dealt: Vec<_> = (0..street.cards_dealt())
                        .filter_map(|_| deck.deal())
                        .collect();
                    s.deal(&dealt).unwrap();
                }
                Phase::Showdown | Phase::Complete(_) => break,
            }
        }
    }
    assert!(
        decisions > 10_000,
        "the fuzz should exercise many decisions, got {decisions}"
    );
}

#[test]
fn no_raise_is_offered_when_a_short_all_in_did_not_reopen_betting() {
    let cfg = hu_cfg(true);
    let mut s = hu([100_000, 2_500]);
    s.apply(Raise(2000)).unwrap();
    s.apply(Raise(2500)).unwrap(); // big blind all-in for 500 more: short
    assert_eq!(legal_actions(&s, &cfg).unwrap(), vec![Fold, Call]);
}

#[test]
fn raises_return_once_the_short_all_ins_add_up_to_a_full_raise() {
    let cfg = hu_cfg(true);
    let mut s = BettingState::new_preflop(&[100_000, 2_600, 3_000], 500, 1000).unwrap();
    s.apply(Raise(2000)).unwrap();
    s.apply(Raise(2600)).unwrap();
    s.apply(Raise(3000)).unwrap();
    let actions = legal_actions(&s, &cfg).unwrap();
    assert!(actions.iter().any(|a| matches!(a, Raise(_))), "{actions:?}");
}
