//! Postflop benchmarks: CFR variants (issue 32), threads, storage and card buckets (issues 39 to
//! 41).
//!
//! `cargo run --release -p postflop-solver --example compare [variants|threads|storage|buckets]`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::Card;
use cfr::Variant;
use game_tree::{build_postflop_tree, PostflopConfig, Seat, SpotRanges, StreetBetting};
use poker_core::{Position, Street};
use postflop_solver::{Buckets, CfrRun, CompactSolver, PostflopSolver, Storage};
use ranges::Range;
use std::time::Instant;

const OOP: &str = "22+,A2s+,K9s+,Q9s+,J9s+,T8s+,98s,87s,76s,65s,ATo+,KJo+";
const IP: &str = "22+,A2s+,K7s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A9o+,KTo+,QJo";

fn config(cards: &str) -> PostflopConfig {
    let board: Vec<Card> = cards.split(' ').map(|c| c.parse().unwrap()).collect();
    let (street, streets) = match board.len() {
        3 => (Street::Flop, 3),
        4 => (Street::Turn, 2),
        _ => (Street::River, 1),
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

const RIVER: &str = "As 7d 2c 9h 3s";
const TURN: &str = "As 7d 2c 9h";
const FLOP: &str = "As 7d 2c";
/// Narrower ranges, so the flop spot fits comfortably in memory.
const FLOP_OOP: &str = "99+,ATs+,KQs,AQo+";
const FLOP_IP: &str = "22+,A9s+,KTs+,QJs,AJo+";

fn ranges(c: &PostflopConfig, oop: &str, ip: &str) -> SpotRanges {
    SpotRanges::new(
        &Range::parse(oop).unwrap(),
        &Range::parse(ip).unwrap(),
        &c.board,
    )
    .unwrap()
}

/// Run to `iterations` and describe the run.
fn timed<S: Storage>(label: &str, mut solver: CfrRun<S>, iterations: u64) {
    let start = Instant::now();
    solver.run(iterations);
    let spent = start.elapsed().as_secs_f64();
    println!(
        "{label:28} {iterations:4} it  {spent:8.2} s  {:.4} % pot  {:.1} MB",
        solver.evaluation().exploitability_pct_of_pot(),
        solver.memory_bytes() as f64 / f64::from(1 << 20)
    );
}

fn solver<S: Storage>(c: &PostflopConfig, r: &SpotRanges, buckets: Buckets) -> CfrRun<S> {
    let tree = build_postflop_tree(c).unwrap();
    CfrRun::with_buckets(tree, r, Variant::dcfr(), buckets).unwrap()
}

fn variants() {
    for (name, cards) in [("river", RIVER), ("turn", TURN)] {
        let c = config(cards);
        let r = ranges(&c, OOP, IP);
        for (label, variant) in [
            ("cfr", Variant::Cfr),
            ("cfr_plus", Variant::CfrPlus),
            ("dcfr", Variant::dcfr()),
        ] {
            for iterations in [50, 100, 200, 400] {
                let tree = build_postflop_tree(&c).unwrap();
                let solver = PostflopSolver::new(tree, &r, variant).unwrap();
                timed(&format!("{name} {label}"), solver, iterations);
            }
        }
    }
}

fn threads() {
    for (name, cards, oop, ip, iterations) in [
        ("turn", TURN, OOP, IP, 400),
        ("flop", FLOP, FLOP_OOP, FLOP_IP, 20),
    ] {
        let c = config(cards);
        let r = ranges(&c, oop, ip);
        for count in [1, 2, 4, 8, 12] {
            let mut run: PostflopSolver = solver(&c, &r, Buckets::default());
            run.set_threads(count);
            timed(&format!("{name} {count} threads"), run, iterations);
        }
    }
}

fn storage() {
    for (name, cards, iterations) in [("river", RIVER, 400), ("turn", TURN, 400)] {
        let c = config(cards);
        let r = ranges(&c, OOP, IP);
        for count in [iterations / 4, iterations] {
            let full: PostflopSolver = solver(&c, &r, Buckets::default());
            timed(&format!("{name} f32"), full, count);
            let small: CompactSolver = solver(&c, &r, Buckets::default());
            timed(&format!("{name} compact"), small, count);
        }
    }
}

fn buckets() {
    for (name, cards) in [("river", RIVER), ("turn", TURN)] {
        let c = config(cards);
        let r = ranges(&c, OOP, IP);
        for limit in [None, Some(200), Some(50), Some(10)] {
            let run: PostflopSolver = solver(&c, &r, Buckets([None, limit, limit]));
            timed(&format!("{name} buckets {limit:?}"), run, 400);
        }
    }
}

fn main() {
    let only = std::env::args().nth(1);
    for (name, run) in [
        ("variants", variants as fn()),
        ("threads", threads),
        ("storage", storage),
        ("buckets", buckets),
    ] {
        if only.as_deref().map_or(true, |o| o == name) {
            run();
        }
    }
}
