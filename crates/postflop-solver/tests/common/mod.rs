//! Spots shared by the solver tests.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::Card;
use cfr::Variant;
use game_tree::{build_postflop_tree, PostflopConfig, Seat, SpotRanges, StreetBetting};
use poker_core::{Position, Street};
use postflop_solver::PostflopSolver;
use ranges::Range;

pub fn board(text: &str) -> Vec<Card> {
    text.split(' ').map(|c| c.parse().unwrap()).collect()
}

pub fn betting(fraction: f64, max_aggressions: u32) -> BettingConfig {
    BettingConfig {
        sizes: vec![vec![SizeSpec::PotFraction(fraction)]],
        max_aggressions,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: false,
    }
}

/// A 10 bb pot, one bet size on every street and no raises.
pub fn config(cards: &str, fraction: f64, stack: u64) -> PostflopConfig {
    let board = board(cards);
    let (street, streets) = match board.len() {
        3 => (Street::Flop, 3),
        4 => (Street::Turn, 2),
        _ => (Street::River, 1),
    };
    let street_betting = StreetBetting {
        oop: betting(fraction, 1),
        ip: betting(fraction, 1),
        allow_donk: true,
        merge_tolerance: None,
        all_in_below_spr: None,
    };
    PostflopConfig {
        street,
        board,
        pot: 10_000,
        big_blind: 1000,
        oop: Seat {
            position: Position::Bb,
            stack,
        },
        ip: Seat {
            position: Position::Btn,
            stack,
        },
        previous_aggressor: None,
        streets: vec![street_betting; streets],
        rake: RakeConfig::none(),
        max_nodes: 100_000,
    }
}

pub fn spot(config: &PostflopConfig, oop: &str, ip: &str) -> SpotRanges {
    SpotRanges::new(
        &Range::parse(oop).unwrap(),
        &Range::parse(ip).unwrap(),
        &config.board,
    )
    .unwrap()
}

pub fn solver(config: &PostflopConfig, oop: &str, ip: &str, variant: Variant) -> PostflopSolver {
    let tree = build_postflop_tree(config).unwrap();
    PostflopSolver::new(tree, &spot(config, oop, ip), variant).unwrap()
}
