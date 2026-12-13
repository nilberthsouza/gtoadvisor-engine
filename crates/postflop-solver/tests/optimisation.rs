//! Milestone 8: every optimisation keeps the results, or says how much it changes them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use cfr::Variant;
use common::{config, spot};
use game_tree::estimate::{estimate_with, Sizing};
use game_tree::{build_postflop_tree, PostflopConfig, Step};
use poker_core::Action;
use postflop_solver::{Buckets, CompactSolver, PostflopSolver};

const OOP: &str = "AK,QQ,T9s,54s,77";
const IP: &str = "AQ,KK,98s,A5s,22";

fn turn() -> PostflopConfig {
    config("Ks 9d 4c 7s", 0.75, 50_000)
}

fn flop() -> PostflopConfig {
    config("Ks 9s 4s", 0.75, 30_000)
}

fn path() -> [Step; 4] {
    let check = Step::Action(Action::Check);
    [check, check, Step::Deal("2h".parse().unwrap()), check]
}

#[test]
fn any_number_of_threads_gives_the_same_bits() {
    for c in [turn(), flop()] {
        let run = |threads| {
            let tree = build_postflop_tree(&c).unwrap();
            let mut s = PostflopSolver::new(tree, &spot(&c, OOP, IP), Variant::dcfr()).unwrap();
            s.set_threads(threads);
            s.run(5);
            (
                s.evaluation(),
                s.strategy_at(&[], true).unwrap(),
                s.strategy_at(&path(), false).unwrap(),
            )
        };
        let one = run(1);
        for threads in [2, 7, 64] {
            assert_eq!(one, run(threads), "{threads} threads");
        }
    }
}

#[test]
fn compact_storage_halves_memory_and_stays_close() {
    let c = turn();
    let ranges = spot(&c, OOP, IP);
    let tree = || build_postflop_tree(&c).unwrap();
    let mut full = PostflopSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    let mut compact = CompactSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    full.run(300);
    compact.run(300);
    let (a, b) = (full.evaluation(), compact.evaluation());
    assert!(
        (compact.memory_bytes() as f64) < 0.56 * full.memory_bytes() as f64,
        "{} {}",
        compact.memory_bytes(),
        full.memory_bytes()
    );
    // The pot is 10,000 chips.
    assert!(b.exploitability_pct_of_pot() < 0.3, "{a:?} {b:?}");
    assert!((a.value[0] - b.value[0]).abs() < 20.0, "{a:?} {b:?}");

    let estimate = estimate_with(
        &tree(),
        &ranges,
        &Sizing {
            compact: true,
            buckets: [None; 3],
        },
    )
    .unwrap();
    assert_eq!(compact.memory_bytes(), estimate.bytes);
}

#[test]
fn only_hands_that_fit_the_board_are_stored() {
    let c = turn();
    let ranges = spot(&c, OOP, IP);
    let tree = build_postflop_tree(&c).unwrap();
    let estimate = estimate_with(&tree, &ranges, &Sizing::default()).unwrap();
    let solver = PostflopSolver::new(tree, &ranges, Variant::dcfr()).unwrap();
    assert_eq!(solver.memory_bytes(), estimate.bytes);
    // River hands that use the river card are never stored.
    assert!(estimate.bytes < estimate.bytes_without_isomorphism);
}

/// With as many buckets as hands, every hand of different strength has its own.
#[test]
fn enough_buckets_change_nothing_measurable() {
    let c = config("As 7d 2c 9h 3s", 1.0, 100_000);
    let ranges = spot(&c, OOP, IP);
    let tree = || build_postflop_tree(&c).unwrap();
    let mut plain = PostflopSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    let buckets = Buckets([None, None, Some(1000)]);
    let mut bucketed =
        PostflopSolver::with_buckets(tree(), &ranges, Variant::dcfr(), buckets).unwrap();
    plain.run(300);
    bucketed.run(300);
    let (a, b) = (plain.evaluation(), bucketed.evaluation());
    assert!((a.value[0] - b.value[0]).abs() < 20.0, "{a:?} {b:?}");
    assert!(b.exploitability_pct_of_pot() < 0.5, "{b:?}");
}

/// Exploitability is measured hand by hand, so a coarse abstraction shows its cost.
#[test]
fn coarse_buckets_save_memory_and_the_loss_is_measured() {
    let c = turn();
    let ranges = spot(&c, OOP, IP);
    let tree = || build_postflop_tree(&c).unwrap();
    let mut plain = PostflopSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    let buckets = Buckets([None, Some(3), Some(3)]);
    let mut coarse =
        PostflopSolver::with_buckets(tree(), &ranges, Variant::dcfr(), buckets).unwrap();
    plain.run(300);
    coarse.run(300);
    assert!(coarse.memory_bytes() * 3 < plain.memory_bytes());
    let (a, b) = (plain.evaluation(), coarse.evaluation());
    assert!(b.exploitability > 2.0 * a.exploitability, "{a:?} {b:?}");
    // Hands of one bucket play alike.
    let node = coarse.strategy_at(&[], false).unwrap();
    let mut distinct: Vec<Vec<u64>> = node
        .frequencies
        .iter()
        .map(|(_, p)| p.iter().map(|x| x.to_bits()).collect())
        .collect();
    distinct.sort();
    distinct.dedup();
    assert!(distinct.len() <= 3, "{}", distinct.len());
}

#[test]
fn zero_buckets_are_refused() {
    let c = turn();
    let tree = build_postflop_tree(&c).unwrap();
    let buckets = Buckets([None, Some(0), None]);
    assert!(
        PostflopSolver::with_buckets(tree, &spot(&c, OOP, IP), Variant::dcfr(), buckets).is_err()
    );
}
