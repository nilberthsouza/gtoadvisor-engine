//! Postflop tree: node counts done by hand, chance nodes and run-out addressing, all-in handling,
//! donk bets, per street and per player sizes, pot conservation and payoffs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::Card;
use engine_core::{EngineRng, ErrorCode};
use game_tree::{
    build_postflop_tree, PostflopConfig, PostflopKind, PostflopNode, PostflopTerminal,
    PostflopTree, Seat, Side, Step, StreetBetting,
};
use poker_core::{Action, Position, Street};
use Action::{Bet, Call, Check, Fold, Raise};

fn betting(fraction: f64, max_aggressions: u32) -> BettingConfig {
    BettingConfig {
        sizes: vec![vec![SizeSpec::PotFraction(fraction)]],
        max_aggressions,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: false,
    }
}

fn half_pot() -> StreetBetting {
    StreetBetting {
        oop: betting(0.5, 1),
        ip: betting(0.5, 1),
        allow_donk: true,
        merge_tolerance: None,
        all_in_below_spr: None,
    }
}

fn card(text: &str) -> Card {
    text.parse().unwrap()
}

/// A 10 bb pot with 100 bb behind, half-pot bets and no raises, starting on `street`.
fn config(street: Street) -> PostflopConfig {
    let board: Vec<Card> = ["As", "7d", "2c", "9h", "3s"]
        .iter()
        .take(street.board_len())
        .map(|c| card(c))
        .collect();
    let streets = match street {
        Street::River => 1,
        Street::Turn => 2,
        _ => 3,
    };
    PostflopConfig {
        street,
        board,
        pot: 10_000,
        big_blind: 1000,
        oop: Seat {
            position: Position::Bb,
            stack: 100_000,
        },
        ip: Seat {
            position: Position::Btn,
            stack: 100_000,
        },
        previous_aggressor: None,
        streets: vec![half_pot(); streets],
        rake: RakeConfig::none(),
        max_nodes: 100_000,
    }
}

fn acts(actions: &[Action]) -> Vec<Step> {
    actions.iter().map(|&a| Step::Action(a)).collect()
}

fn node<'a>(tree: &'a PostflopTree, path: &[Step]) -> &'a PostflopNode {
    tree.node(tree.find(path).expect("path not in tree"))
        .unwrap()
}

fn leaf(tree: &PostflopTree, path: &[Step]) -> PostflopTerminal {
    match node(tree, path) {
        PostflopNode::Terminal(t) => t.clone(),
        other => panic!("{path:?} is not a leaf: {other:?}"),
    }
}

fn offered(tree: &PostflopTree, path: &[Step]) -> Vec<Action> {
    match node(tree, path) {
        PostflopNode::Decision(d) => d.edges.iter().map(|e| e.0).collect(),
        other => panic!("{path:?} is not a decision: {other:?}"),
    }
}

fn count(tree: &PostflopTree) -> (usize, usize, usize) {
    let mut out = (0, 0, 0);
    for id in 0..tree.len() {
        match tree.node(id).unwrap() {
            PostflopNode::Decision(_) => out.0 += 1,
            PostflopNode::Chance { .. } => out.1 += 1,
            PostflopNode::Terminal(_) => out.2 += 1,
        }
    }
    out
}

#[test]
fn river_tree_matches_the_hand_count() {
    // OOP: check or bet. After a check IP: check or bet. Facing a bet: fold or call.
    let tree = build_postflop_tree(&config(Street::River)).unwrap();
    assert_eq!(count(&tree), (4, 0, 5));
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5000)]);
    assert_eq!(offered(&tree, &acts(&[Bet(5000)])), vec![Fold, Call]);
    assert_eq!(offered(&tree, &acts(&[Check])), vec![Check, Bet(5000)]);
    let shown = leaf(&tree, &acts(&[Check, Check]));
    assert_eq!((shown.kind, shown.pot), (PostflopKind::Showdown, 10_000));
    let folded = leaf(&tree, &acts(&[Check, Bet(5000), Fold]));
    assert_eq!(folded.kind, PostflopKind::Fold { winner: Side::Ip });
}

#[test]
fn turn_and_flop_trees_match_the_hand_count() {
    // Turn: 4 decisions, 2 folds, and 3 closed lines, each a river card then the 9-node river.
    let turn = build_postflop_tree(&config(Street::Turn)).unwrap();
    assert_eq!(count(&turn), (16, 3, 17));
    // Flop: the same shape again over three turn subtrees of 36 nodes.
    let flop = build_postflop_tree(&config(Street::Flop)).unwrap();
    assert_eq!(flop.len(), 4 + 2 + 3 + 3 * 36);
    assert_eq!(flop.decision_count(), 4 + 3 * 16);
}

#[test]
fn chance_nodes_are_addressed_by_the_card_dealt() {
    let tree = build_postflop_tree(&config(Street::Turn)).unwrap();
    let closed = acts(&[Check, Check]);
    assert!(matches!(
        node(&tree, &closed),
        PostflopNode::Chance {
            street: Street::River,
            ..
        }
    ));
    let mut path = closed.clone();
    path.push(Step::Deal(card("Kd")));
    assert_eq!(offered(&tree, &path), vec![Check, Bet(5000)]);
    // A card already on the board cannot be dealt, and a deal is not an action.
    let mut dead = closed.clone();
    dead.push(Step::Deal(card("As")));
    assert_eq!(tree.find(&dead), None);
    let mut skipped = closed;
    skipped.push(Step::Action(Check));
    assert_eq!(tree.find(&skipped), None);
    assert_eq!(tree.find(&[Step::Deal(card("Kd"))]), None);
}

#[test]
fn a_card_cannot_be_dealt_twice_on_one_path() {
    let tree = build_postflop_tree(&config(Street::Flop)).unwrap();
    let mut path = acts(&[Check, Check]);
    path.push(Step::Deal(card("Kd")));
    path.extend(acts(&[Check, Check]));
    let mut again = path.clone();
    again.push(Step::Deal(card("Kd")));
    assert_eq!(tree.find(&again), None);
    path.push(Step::Deal(card("Kh")));
    assert!(tree.find(&path).is_some());
}

#[test]
fn bets_grow_with_the_pot_across_streets() {
    let tree = build_postflop_tree(&config(Street::Turn)).unwrap();
    let mut path = acts(&[Bet(5000), Call]);
    path.push(Step::Deal(card("Kd")));
    assert_eq!(offered(&tree, &path), vec![Check, Bet(10_000)]);
    path.extend(acts(&[Bet(10_000), Call]));
    let end = leaf(&tree, &path);
    assert_eq!((end.pot, end.contributions), (40_000, [15_000, 15_000]));
    assert_eq!(end.street, Street::River);
}

#[test]
fn a_called_all_in_ends_the_tree_without_more_cards_to_bet_on() {
    let mut c = config(Street::Flop);
    c.oop.stack = 5000;
    c.ip.stack = 5000;
    let tree = build_postflop_tree(&c).unwrap();
    let end = leaf(&tree, &acts(&[Bet(5000), Call]));
    assert_eq!(end.kind, PostflopKind::Showdown);
    assert_eq!((end.street, end.pot), (Street::Flop, 20_000));
}

#[test]
fn a_short_caller_gets_the_uncalled_chips_back() {
    let mut c = config(Street::River);
    c.ip.stack = 2000;
    let tree = build_postflop_tree(&c).unwrap();
    let end = leaf(&tree, &acts(&[Bet(5000), Call]));
    assert_eq!((end.pot, end.contributions), (14_000, [2000, 2000]));
}

#[test]
fn raises_are_offered_up_to_the_cap() {
    let mut c = config(Street::River);
    c.streets[0].ip = betting(1.0, 2);
    let tree = build_postflop_tree(&c).unwrap();
    // Raise by the pot after calling: 5 + (10 + 5 + 5) = 25 bb.
    assert_eq!(
        offered(&tree, &acts(&[Bet(5000)])),
        vec![Fold, Call, Raise(25_000)]
    );
    // OOP's cap is one aggression, so it cannot re-raise.
    assert_eq!(
        offered(&tree, &acts(&[Bet(5000), Raise(25_000)])),
        vec![Fold, Call]
    );
}

#[test]
fn sizes_differ_per_player_and_per_street() {
    let mut c = config(Street::Turn);
    c.streets[0].ip = betting(1.0, 1);
    c.streets[1].oop = betting(0.25, 1);
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5000)]);
    assert_eq!(offered(&tree, &acts(&[Check])), vec![Check, Bet(10_000)]);
    let mut river = acts(&[Check, Check]);
    river.push(Step::Deal(card("Kd")));
    assert_eq!(offered(&tree, &river), vec![Check, Bet(2500)]);
}

#[test]
fn donk_bets_can_be_forbidden() {
    let mut c = config(Street::Turn);
    c.previous_aggressor = Some(Side::Ip);
    for s in &mut c.streets {
        s.allow_donk = false;
    }
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check]);
    assert_eq!(offered(&tree, &acts(&[Check])), vec![Check, Bet(5000)]);
    // Checked through: nobody holds the initiative, so OOP may lead the river.
    let mut checked = acts(&[Check, Check]);
    checked.push(Step::Deal(card("Kd")));
    assert_eq!(offered(&tree, &checked), vec![Check, Bet(5000)]);
    // IP bet the turn and was called: OOP may not lead the river.
    let mut called = acts(&[Check, Bet(5000), Call]);
    called.push(Step::Deal(card("Kd")));
    assert_eq!(offered(&tree, &called), vec![Check]);

    c.previous_aggressor = Some(Side::Oop);
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5000)]);
}

#[test]
fn payoffs_with_rake() {
    let mut c = config(Street::River);
    c.rake = RakeConfig {
        percent: 5.0,
        cap: None,
        no_flop_no_drop: true,
    };
    let tree = build_postflop_tree(&c).unwrap();
    // The uncalled bet goes back before rake is taken.
    let folded = leaf(&tree, &acts(&[Bet(5000), Fold]));
    assert_eq!((folded.pot, folded.rake), (10_000, 500));
    assert_eq!(folded.payoffs(None), [9500.0, 0.0]);
    // A fold ignores any showdown winner passed in.
    assert_eq!(folded.payoffs(Some(Side::Ip)), [9500.0, 0.0]);

    let called = leaf(&tree, &acts(&[Bet(5000), Call]));
    assert_eq!((called.pot, called.rake), (20_000, 1000));
    assert_eq!(called.payoffs(Some(Side::Oop)), [14_000.0, -5000.0]);
    assert_eq!(called.payoffs(Some(Side::Ip)), [-5000.0, 14_000.0]);
    assert_eq!(called.payoffs(None), [4500.0, 4500.0]);
}

#[test]
fn every_leaf_conserves_chips() {
    let mut rng = EngineRng::new(0x6006);
    for _ in 0..200 {
        let street = [Street::Flop, Street::Turn, Street::River][rng.below(3) as usize];
        let mut c = config(street);
        c.pot = 1000 + rng.below(30_000);
        c.oop.stack = 1000 + rng.below(60_000);
        c.ip.stack = 1000 + rng.below(60_000);
        c.rake = RakeConfig {
            percent: rng.below(10) as f64,
            cap: Some(rng.below(3000)),
            no_flop_no_drop: true,
        };
        for s in &mut c.streets {
            s.oop = betting(0.25 + rng.below(8) as f64 * 0.25, 1);
            s.ip = betting(0.25 + rng.below(8) as f64 * 0.25, 2);
            s.ip.always_all_in = rng.below(2) == 0;
        }
        let tree = build_postflop_tree(&c).unwrap();
        tree.check().unwrap();
        let max = c.oop.stack.min(c.ip.stack);
        for id in 0..tree.len() {
            let Some(PostflopNode::Terminal(t)) = tree.node(id) else {
                continue;
            };
            // Heads-up, once the uncalled part is returned both have put in the same.
            assert_eq!(t.contributions[0], t.contributions[1]);
            assert!(t.contributions[0] <= max);
            assert_eq!(t.pot, c.pot + t.contributions[0] + t.contributions[1]);
            for winner in [Some(Side::Oop), Some(Side::Ip), None] {
                let sum: f64 = t.payoffs(winner).iter().sum();
                assert!((sum - (c.pot as f64 - t.rake as f64)).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn the_same_configuration_gives_the_same_tree() {
    let c = config(Street::Flop);
    assert_eq!(
        build_postflop_tree(&c).unwrap(),
        build_postflop_tree(&c).unwrap()
    );
}

#[test]
fn invalid_configurations_are_refused() {
    let broken: [fn(&mut PostflopConfig); 9] = [
        |c| c.street = Street::Preflop,
        |c| c.board.truncate(2),
        |c| c.board[1] = c.board[0],
        |c| c.pot = 0,
        |c| c.ip.stack = 0,
        |c| c.ip.position = c.oop.position,
        |c| {
            c.streets.pop();
        },
        |c| c.streets[2].ip.max_aggressions = 0,
        |c| c.rake.percent = 101.0,
    ];
    for (i, break_it) in broken.iter().enumerate() {
        let mut c = config(Street::Flop);
        break_it(&mut c);
        let error = build_postflop_tree(&c).expect_err("case accepted");
        assert_eq!(error.code, ErrorCode::InvalidRequest, "case {i}");
    }
    let mut c = config(Street::Flop);
    c.max_nodes = 50;
    let error = build_postflop_tree(&c).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnsupportedConfiguration);
}

#[test]
fn close_sizes_merge_into_the_larger_one() {
    let mut c = config(Street::River);
    c.streets[0].oop.sizes = vec![vec![
        SizeSpec::PotFraction(0.5),
        SizeSpec::PotFraction(0.52),
        SizeSpec::PotFraction(1.0),
    ]];
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(
        offered(&tree, &[]),
        vec![Check, Bet(5000), Bet(5200), Bet(10_000)]
    );
    c.streets[0].merge_tolerance = Some(0.1);
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5200), Bet(10_000)]);
}

#[test]
fn a_low_spr_adds_all_in() {
    let mut c = config(Street::River);
    c.oop.stack = 20_000;
    c.ip.stack = 20_000;
    c.streets[0].all_in_below_spr = Some(1.0);
    // SPR 2: nothing changes.
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5000)]);
    c.streets[0].all_in_below_spr = Some(2.0);
    let tree = build_postflop_tree(&c).unwrap();
    assert_eq!(offered(&tree, &[]), vec![Check, Bet(5000), Bet(20_000)]);
    c.streets[0].all_in_below_spr = Some(0.0);
    assert!(build_postflop_tree(&c).is_err());
    c.streets[0].all_in_below_spr = None;
    c.streets[0].merge_tolerance = Some(1.0);
    assert!(build_postflop_tree(&c).is_err());
}
