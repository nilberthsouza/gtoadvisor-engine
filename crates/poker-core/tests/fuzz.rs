//! Random play, legal and illegal: chips are always conserved, errors never change the state,
//! and every hand terminates.

use cards::{CardSet, Deck};
use engine_core::EngineRng;
use poker_core::{Action, BettingState, Phase};

fn random_action(rng: &mut EngineRng, s: &BettingState) -> Action {
    let p = &s.players()[s.to_act()];
    let max_to = p.street_commit + p.stack;
    match rng.below(7) {
        0 => Action::Fold,
        1 => Action::Check,
        2 | 3 => Action::Call,
        4 => Action::Bet(rng.below(max_to + 2)),
        _ => Action::Raise(rng.below(max_to + 2)),
    }
}

#[test]
fn random_hands_conserve_chips_and_terminate() {
    let mut rng = EngineRng::stream(2026, "poker-core-fuzz");
    let mut finished = 0;
    for _ in 0..3000 {
        let n = 2 + rng.below(8) as usize;
        let stacks: Vec<u64> = (0..n).map(|_| 1 + rng.below(200_000)).collect();
        let Ok(mut s) = BettingState::new_preflop(&stacks, 500, 1000) else {
            continue;
        };
        let mut deck = Deck::new();
        deck.shuffle(&mut rng);
        let mut steps = 0;
        loop {
            s.check_invariants().unwrap();
            steps += 1;
            assert!(steps < 5000, "hand did not terminate");
            match s.phase() {
                Phase::Betting => {
                    let before = s.clone();
                    let action = random_action(&mut rng, &s);
                    if s.apply(action).is_err() {
                        assert_eq!(s, before, "a rejected action changed the state");
                        // Progress is always possible with a legal fallback.
                        let fallback = if s.to_call() == 0 {
                            Action::Check
                        } else {
                            Action::Call
                        };
                        s.apply(fallback).unwrap();
                    }
                }
                Phase::AwaitingBoard(street) => {
                    let dealt: Vec<_> = (0..street.cards_dealt())
                        .filter_map(|_| deck.deal())
                        .collect();
                    s.deal(&dealt).unwrap();
                }
                Phase::Showdown | Phase::Complete(_) => {
                    finished += 1;
                    assert!(CardSet::from_cards(s.board()).is_ok());
                    break;
                }
            }
        }
    }
    assert!(
        finished > 2000,
        "most generated hands should be playable, got {finished}"
    );
}
