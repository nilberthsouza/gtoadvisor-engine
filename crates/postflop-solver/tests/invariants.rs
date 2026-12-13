//! Properties every solve must keep: normalised strategies, falling exploitability, memory as
//! estimated, `f32` storage close to `f64`, determinism and an orderly stop.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use cfr::Variant;
use common::{config, solver, spot};
use game_tree::{build_postflop_tree, estimate::estimate, PostflopNode, PostflopTree, Step};
use poker_core::Action;
use postflop_solver::{Limits, PostflopSolver, PreciseSolver, Stop};
use std::ops::ControlFlow;

const OOP: &str = "AK,QQ,T9s,54s";
const IP: &str = "AQ,KK,98s,A5s";

fn turn() -> game_tree::PostflopConfig {
    config("Ks 9d 4c 7s", 0.75, 50_000)
}

#[test]
fn every_strategy_is_a_distribution() {
    let mut s = solver(&turn(), OOP, IP, Variant::dcfr());
    s.run(20);
    let check = [Step::Action(Action::Check)];
    let river = [
        check[0],
        check[0],
        Step::Deal("2h".parse().unwrap()),
        check[0],
    ];
    for path in [&[][..], &check, &river] {
        let node = s.strategy_at(path, false).unwrap();
        assert!(!node.frequencies.is_empty());
        for (combo, probabilities) in node.frequencies {
            let sum: f64 = probabilities.iter().sum();
            assert!((sum - 1.0).abs() < 1e-6, "{combo} {probabilities:?}");
            assert!(probabilities.iter().all(|p| (0.0..=1.0).contains(p)));
        }
    }
}

#[test]
fn bad_paths_are_refused() {
    let s = solver(&turn(), OOP, IP, Variant::dcfr());
    let check = Step::Action(Action::Check);
    let on_board = Step::Deal("Ks".parse().unwrap());
    for path in [
        vec![on_board],
        vec![Step::Action(Action::Call)],
        vec![check, check, on_board],
        vec![check, check],
    ] {
        assert!(s.strategy_at(&path, false).is_err(), "{path:?}");
    }
}

#[test]
fn exploitability_falls_with_iterations() {
    for variant in [Variant::Cfr, Variant::CfrPlus, Variant::dcfr()] {
        let mut s = solver(&turn(), OOP, IP, variant);
        s.run(10);
        let early = s.evaluation().exploitability;
        s.run(190);
        let late = s.evaluation().exploitability;
        assert!(
            late >= -1e-6 && late < early / 4.0,
            "{variant:?} {early} {late}"
        );
    }
}

#[test]
fn rake_is_taken_and_the_value_drops() {
    let mut raked = turn();
    raked.rake.percent = 5.0;
    let mut s = solver(&raked, OOP, IP, Variant::dcfr());
    s.run(100);
    let value = s.evaluation().value;
    assert!(value[0] + value[1] < 10_000.0 - 300.0, "{value:?}");
}

#[test]
fn memory_is_what_the_estimate_says() {
    for cards in ["Ks 9d 4c 7s 2h", "Ks 9d 4c 7s", "Ks 9s 4s"] {
        let c = config(cards, 0.75, 30_000);
        let tree = build_postflop_tree(&c).unwrap();
        let expected = estimate(&tree, &spot(&c, "AK,QQ", "AQ,KK")).unwrap();
        let s = solver(&c, "AK,QQ", "AQ,KK", Variant::dcfr());
        assert_eq!(s.memory_bytes(), expected.bytes, "{cards}");
        assert_eq!(s.boards_per_street(), expected.boards, "{cards}");
        assert!(matches!(
            s.tree().node(PostflopTree::ROOT),
            Some(PostflopNode::Decision(_))
        ));
    }
}

#[test]
fn f32_storage_agrees_with_f64() {
    let c = turn();
    let tree = || build_postflop_tree(&c).unwrap();
    let ranges = spot(&c, OOP, IP);
    let mut single = PostflopSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    let mut double = PreciseSolver::new(tree(), &ranges, Variant::dcfr()).unwrap();
    single.run(300);
    double.run(300);
    let (a, b) = (single.evaluation(), double.evaluation());
    // Chips; the pot is 10,000.
    assert!((a.value[0] - b.value[0]).abs() < 2.0, "{a:?} {b:?}");
    assert!(
        (a.exploitability - b.exploitability).abs() < 2.0,
        "{a:?} {b:?}"
    );
    assert_eq!(double.memory_bytes(), 2 * single.memory_bytes());
}

#[test]
fn the_same_run_gives_the_same_bits() {
    let run = || {
        let mut s = solver(&turn(), OOP, IP, Variant::dcfr());
        s.run(25);
        (s.evaluation(), s.strategy_at(&[], true).unwrap())
    };
    assert_eq!(run(), run());
}

#[test]
fn batches_do_not_change_the_result() {
    let run = |batch| {
        let mut s = solver(&turn(), OOP, IP, Variant::dcfr());
        let limits = Limits {
            iterations: 30,
            batch,
            target_percent_pot: None,
        };
        let report = s.solve(limits, |_, _| ControlFlow::Continue(()));
        assert_eq!((report.iterations, report.stop), (30, Stop::Iterations));
        report.evaluation
    };
    assert_eq!(run(7), run(30));
}

#[test]
fn the_loop_stops_at_a_boundary_with_a_usable_strategy() {
    let mut s = solver(&turn(), OOP, IP, Variant::dcfr());
    let mut seen = Vec::new();
    let limits = Limits {
        iterations: 1000,
        batch: 5,
        target_percent_pot: None,
    };
    let report = s.solve(limits, |done, _| {
        seen.push(done);
        if done >= 10 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert_eq!(seen, [5, 10]);
    assert_eq!((report.iterations, report.stop), (10, Stop::Interrupted));
    assert!(!s.strategy_at(&[], false).unwrap().frequencies.is_empty());

    let target = Limits {
        iterations: 5000,
        batch: 10,
        target_percent_pot: Some(1.0),
    };
    let report = s.solve(target, |_, _| ControlFlow::Continue(()));
    assert_eq!(report.stop, Stop::TargetMet);
    assert!(report.evaluation.exploitability_pct_of_pot() <= 1.0);
    assert!(report.iterations < 5010);
}
