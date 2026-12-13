//! Compare CFR, CFR+ and DCFR on river and turn spots (issue 32).
//!
//! `cargo run --release -p postflop-solver --example compare`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::Card;
use cfr::Variant;
use game_tree::{build_postflop_tree, PostflopConfig, Seat, SpotRanges, StreetBetting};
use poker_core::{Position, Street};
use postflop_solver::PostflopSolver;
use ranges::Range;
use std::time::Instant;

const OOP: &str = "22+,A2s+,K9s+,Q9s+,J9s+,T8s+,98s,87s,76s,65s,ATo+,KJo+";
const IP: &str = "22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A9o+,KTo+,QJo";

fn config(cards: &str) -> PostflopConfig {
    let board: Vec<Card> = cards.split(' ').map(|c| c.parse().unwrap()).collect();
    let (street, streets) = if board.len() == 4 {
        (Street::Turn, 2)
    } else {
        (Street::River, 1)
    };
    let betting = BettingConfig {
        sizes: vec![
            vec![SizeSpec::PotFraction(0.75)],
            vec![SizeSpec::Multiple(3.0)],
        ],
        max_aggressions: 2,
        always_all_in: false,
        all_in_stack_fraction: Some(0.67),
        allow_open_limp: false,
    };
    let street_betting = StreetBetting {
        oop: betting.clone(),
        ip: betting,
        allow_donk: true,
        merge_tolerance: None,
        all_in_below_spr: None,
    };
    let seat = |position| Seat {
        position,
        stack: 50_000,
    };
    PostflopConfig {
        street,
        board,
        pot: 10_000,
        big_blind: 1000,
        oop: seat(Position::Bb),
        ip: seat(Position::Btn),
        previous_aggressor: None,
        streets: vec![street_betting; streets],
        rake: RakeConfig::none(),
        max_nodes: 100_000,
    }
}

fn main() {
    for (name, cards) in [("river", "As 7d 2c 9h 3s"), ("turn", "As 7d 2c 9h")] {
        let c = config(cards);
        let ranges = SpotRanges::new(
            &Range::parse(OOP).unwrap(),
            &Range::parse(IP).unwrap(),
            &c.board,
        )
        .unwrap();
        for (label, variant) in [
            ("cfr", Variant::Cfr),
            ("cfr_plus", Variant::CfrPlus),
            ("dcfr", Variant::dcfr()),
        ] {
            let tree = build_postflop_tree(&c).unwrap();
            let mut solver = PostflopSolver::new(tree, &ranges, variant).unwrap();
            let mut spent = 0.0;
            for checkpoint in [50u64, 100, 200, 400] {
                let start = Instant::now();
                solver.run(checkpoint - solver.iterations());
                spent += start.elapsed().as_secs_f64();
                println!(
                    "{name} {label:8} {checkpoint:4} it  {spent:8.2} s  {:.4} % pot  {} MB",
                    solver.evaluation().exploitability_pct_of_pot(),
                    solver.memory_bytes() >> 20
                );
            }
        }
    }
}
