//! Random configurations: every line of the tree is legal under the rules engine, chips are
//! conserved and boards are validated.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::{Card, Deck};
use engine_core::EngineRng;
use game_tree::{
    build_postflop_tree, PostflopConfig, PostflopNode, PostflopTree, Seat, Side, StreetBetting,
};
use poker_core::{BettingState, Phase, Position, Street};

fn random_betting(rng: &mut EngineRng) -> BettingConfig {
    let size = |rng: &mut EngineRng| SizeSpec::PotFraction(0.25 + rng.below(8) as f64 * 0.25);
    BettingConfig {
        sizes: vec![vec![size(rng), size(rng)], vec![SizeSpec::Multiple(3.0)]],
        max_aggressions: 1 + rng.below(2) as u32,
        always_all_in: rng.below(3) == 0,
        all_in_stack_fraction: (rng.below(2) == 0).then_some(0.67),
        allow_open_limp: false,
    }
}

fn random_config(rng: &mut EngineRng) -> PostflopConfig {
    let street = [Street::Turn, Street::River, Street::Flop][rng.below(3) as usize];
    let mut deck = Deck::new();
    deck.shuffle(rng);
    let board: Vec<Card> = (0..street.board_len())
        .filter_map(|_| deck.deal())
        .collect();
    let streets = (0..6 - street.board_len())
        .map(|_| StreetBetting {
            oop: random_betting(rng),
            ip: random_betting(rng),
            allow_donk: rng.below(2) == 0,
            merge_tolerance: (rng.below(2) == 0).then_some(0.2),
            all_in_below_spr: (rng.below(2) == 0).then_some(2.0),
        })
        .collect();
    PostflopConfig {
        street,
        board,
        pot: 1000 + rng.below(40_000),
        big_blind: 1000,
        oop: Seat {
            position: Position::Bb,
            stack: 500 + rng.below(80_000),
        },
        ip: Seat {
            position: Position::Btn,
            stack: 500 + rng.below(80_000),
        },
        previous_aggressor: [None, Some(Side::Oop), Some(Side::Ip)][rng.below(3) as usize],
        streets,
        rake: RakeConfig {
            percent: rng.below(8) as f64,
            cap: Some(rng.below(4000)),
            no_flop_no_drop: false,
        },
        max_nodes: 3_000_000,
    }
}

fn replay(tree: &PostflopTree, id: usize, state: &BettingState, config: &PostflopConfig) {
    match tree.node(id).unwrap() {
        PostflopNode::Decision(d) => {
            assert_eq!(state.phase(), Phase::Betting);
            assert_eq!(d.player.index(), state.to_act());
            assert_eq!((d.pot, d.to_call), (state.pot(), state.to_call()));
            assert_eq!(d.street, state.street());
            for &(action, child) in &d.edges {
                let mut next = state.clone();
                next.apply(action).unwrap();
                replay(tree, child, &next, config);
            }
        }
        PostflopNode::Chance { street, child } => {
            assert_eq!(state.phase(), Phase::AwaitingBoard(*street));
            let card = Card::all().find(|c| !state.board().contains(c)).unwrap();
            let mut next = state.clone();
            next.deal(&[card]).unwrap();
            replay(tree, *child, &next, config);
        }
        PostflopNode::Terminal(t) => {
            assert_ne!(state.phase(), Phase::Betting);
            let spent = [
                config.oop.stack - state.players()[0].stack,
                config.ip.stack - state.players()[1].stack,
            ];
            let matched = spent[0].min(spent[1]);
            assert_eq!(t.contributions, [matched, matched]);
            assert_eq!(t.pot, config.pot + 2 * matched);
            assert!(t.rake <= t.pot);
        }
    }
}

#[test]
fn every_line_of_random_trees_is_legal() {
    let mut rng = EngineRng::new(30);
    for _ in 0..60 {
        let config = random_config(&mut rng);
        let tree = build_postflop_tree(&config).unwrap();
        tree.check().unwrap();
        let root = BettingState::new_postflop(
            config.street,
            &config.board,
            config.pot,
            &[
                (config.oop.position, config.oop.stack),
                (config.ip.position, config.ip.stack),
            ],
            config.big_blind,
        )
        .unwrap();
        replay(&tree, PostflopTree::ROOT, &root, &config);
    }
}

#[test]
fn a_repeated_board_card_is_always_refused() {
    let mut rng = EngineRng::new(31);
    for _ in 0..60 {
        let mut config = random_config(&mut rng);
        let last = config.board.len() - 1;
        config.board[last] = config.board[rng.below(last as u64) as usize];
        assert!(build_postflop_tree(&config).is_err());
    }
}
