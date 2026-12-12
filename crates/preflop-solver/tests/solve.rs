//! Slice b: vectorised CFR on a heads-up jam-or-fold tree (10 bb, no limping).
//!
//! The tree has two decisions: the button jams or folds, the big blind calls or folds. Payoffs are
//! fixed by chip accounting (folds) or by the class equity matrix (showdown), so several results
//! can be computed by hand.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use cards::{HandClass, NUM_CLASSES};
use cfr::Variant;
use engine_core::ErrorCode;
use game_tree::{build_preflop_tree, GameTree, PreflopConfig};
use preflop_solver::{EquityMatrix, Matchups, PreflopSolver};
use std::sync::OnceLock;

const BB: f64 = 1000.0;

fn matrix() -> &'static (Matchups, EquityMatrix) {
    static CELL: OnceLock<(Matchups, EquityMatrix)> = OnceLock::new();
    CELL.get_or_init(|| (Matchups::new(), EquityMatrix::compute(60, 17)))
}

fn jam_only() -> BettingConfig {
    BettingConfig {
        sizes: vec![vec![SizeSpec::AllIn]],
        max_aggressions: 4,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: false,
    }
}

fn tree_with(stacks: Vec<u64>, rake: RakeConfig) -> GameTree {
    build_preflop_tree(&PreflopConfig {
        stacks,
        small_blind: 500,
        big_blind: 1000,
        ante: 0,
        betting: jam_only(),
        rake,
        max_nodes: 10_000,
    })
    .unwrap()
}

fn tree() -> GameTree {
    tree_with(vec![10_000, 10_000], RakeConfig::none())
}

fn class(name: &str) -> usize {
    let high = name.chars().next().unwrap();
    let low = name.chars().nth(1).unwrap();
    let suited = name.ends_with('s');
    let rank = |c: char| cards::Rank::from_char(c).unwrap();
    let found = if high == low {
        HandClass::pair(rank(high))
    } else {
        HandClass::new(rank(high), rank(low), suited).unwrap()
    };
    found.index()
}

fn full() -> Vec<f64> {
    vec![1.0; NUM_CLASSES]
}

fn only(names: &[&str]) -> Vec<f64> {
    let mut v = vec![0.0; NUM_CLASSES];
    for n in names {
        v[class(n)] = 1.0;
    }
    v
}

fn solver<'a>(tree: &'a GameTree, ranges: [Vec<f64>; 2], v: Variant) -> PreflopSolver<'a> {
    let (m, e) = matrix();
    PreflopSolver::new(tree, ranges, m, e, v).unwrap()
}

#[test]
fn forced_fold_pays_the_blinds_exactly() {
    // The button holds kings against aces: jamming loses, folding loses the small blind (500).
    let t = tree();
    let mut s = solver(&t, [only(&["KK"]), only(&["AA"])], Variant::CfrPlus);
    s.run(500);
    let e = s.evaluation();
    assert!(
        (e.value[0] + 500.0).abs() < 25.0,
        "button EV {}",
        e.value[0]
    );
    assert!((e.value[0] + e.value[1]).abs() < 1e-6, "zero-sum");
}

#[test]
fn jam_and_fold_wins_the_big_blind_exactly() {
    // Aces against kings: the button jams and the big blind folds (losing 1000 beats losing 6400).
    let t = tree();
    let mut s = solver(&t, [only(&["AA"]), only(&["KK"])], Variant::CfrPlus);
    s.run(500);
    let e = s.evaluation();
    assert!(
        (e.value[0] - 1000.0).abs() < 25.0,
        "button EV {}",
        e.value[0]
    );
    assert!((e.value[0] + e.value[1]).abs() < 1e-6, "zero-sum");
}

#[test]
fn showdown_value_uses_the_equity_matrix() {
    // Both players hold only aces. Jam and call: the pot is 20000, the share 1/2, cost 10000, so
    // the button's EV is 0 whatever it plays except a fold (-500) or the BB folding (+1000).
    let t = tree();
    let mut s = solver(&t, [only(&["AA"]), only(&["AA"])], Variant::CfrPlus);
    s.run(1000);
    let e = s.evaluation();
    // Calling a jam is worth 0 and folding costs 1000, so the BB calls; the button then jams (0 > -500).
    assert!(e.value[0].abs() < 25.0, "button EV {}", e.value[0]);
}

#[test]
fn solving_makes_the_strategy_hard_to_exploit() {
    let t = tree();
    let mut s = solver(&t, [full(), full()], Variant::CfrPlus);
    let before = s.evaluation().exploitability;
    s.run(1500);
    let e = s.evaluation();
    assert!(
        before > 100.0,
        "uniform play should be clearly exploitable: {before}"
    );
    assert!(e.exploitability >= -1e-9);
    assert!(
        e.exploitability < 0.03 * BB,
        "exploitability {} chips",
        e.exploitability
    );
    assert!((e.value[0] + e.value[1]).abs() < 1e-6, "zero-sum");
    assert_eq!(e.root_pot, 1500);
}

#[test]
fn strong_hands_jam_more_and_call_more_than_weak_ones() {
    let t = tree();
    let mut s = solver(&t, [full(), full()], Variant::CfrPlus);
    s.run(1500);
    let strategy = s.average_strategy();
    let root = 0;
    // Edge order at each decision follows `legal_actions`: fold first, then the jam / call.
    let jam = |c: &str| strategy.probability(root, 1, class(c));
    assert!(jam("AA") > 0.95, "AA jam {}", jam("AA"));
    assert!(
        jam("AA") > jam("72o") + 0.5,
        "AA {} vs 72o {}",
        jam("AA"),
        jam("72o")
    );
    let facing = t.find(&[poker_core::Action::Raise(10_000)]).unwrap();
    let call = |c: &str| strategy.probability(facing, 1, class(c));
    assert!(call("AA") > 0.95, "AA call {}", call("AA"));
    assert!(call("32o") < 0.05, "32o call {}", call("32o"));
}

#[test]
fn every_variant_converges() {
    let t = tree();
    for v in [Variant::Cfr, Variant::CfrPlus, Variant::dcfr()] {
        let mut s = solver(&t, [full(), full()], v);
        s.run(2000);
        let e = s.evaluation();
        assert!(
            e.exploitability < 0.05 * BB,
            "{v:?}: {} chips",
            e.exploitability
        );
    }
}

#[test]
fn average_strategy_sums_to_one_per_hand() {
    let t = tree();
    let mut s = solver(&t, [full(), full()], Variant::CfrPlus);
    s.run(50);
    let strategy = s.average_strategy();
    for node in [0, t.find(&[poker_core::Action::Raise(10_000)]).unwrap()] {
        for c in 0..NUM_CLASSES {
            let sum = strategy.probability(node, 0, c) + strategy.probability(node, 1, c);
            assert!((sum - 1.0).abs() < 1e-9, "node {node} class {c}: {sum}");
        }
    }
}

#[test]
fn same_inputs_give_identical_strategies() {
    let t = tree();
    let run = || {
        let mut s = solver(&t, [full(), full()], Variant::CfrPlus);
        s.run(100);
        s.average_strategy()
    };
    assert_eq!(run(), run());
}

#[test]
fn rake_and_extra_players_are_rejected() {
    let (m, e) = matrix();
    let raked = tree_with(
        vec![10_000, 10_000],
        RakeConfig {
            percent: 5.0,
            cap: None,
            no_flop_no_drop: false,
        },
    );
    let err = PreflopSolver::new(&raked, [full(), full()], m, e, Variant::CfrPlus).err();
    assert_eq!(
        err.map(|e| e.code),
        Some(ErrorCode::UnsupportedConfiguration)
    );

    let three = tree_with(vec![10_000; 3], RakeConfig::none());
    let err = PreflopSolver::new(&three, [full(), full()], m, e, Variant::CfrPlus).err();
    assert_eq!(
        err.map(|e| e.code),
        Some(ErrorCode::UnsupportedConfiguration)
    );
}

#[test]
fn bad_ranges_are_rejected() {
    let (m, e) = matrix();
    let t = tree();
    let empty = vec![0.0; NUM_CLASSES];
    let err = PreflopSolver::new(&t, [empty, full()], m, e, Variant::CfrPlus).err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidRequest));
    let short = vec![1.0; 10];
    let err = PreflopSolver::new(&t, [short, full()], m, e, Variant::CfrPlus).err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidRequest));
    let mut negative = full();
    negative[0] = -0.5;
    let err = PreflopSolver::new(&t, [negative, full()], m, e, Variant::CfrPlus).err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::InvalidRequest));
}

#[test]
fn the_hook_sees_every_iteration_and_can_stop_the_run() {
    let t = tree();
    let mut s = solver(&t, [full(), full()], Variant::CfrPlus);
    let mut seen = Vec::new();
    let ran = s.run_with(10, |n| {
        seen.push(n);
        if n == 3 {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    });
    assert_eq!(ran, 3);
    assert_eq!(seen, vec![1, 2, 3]);
    assert_eq!(s.iterations(), 3);
    // Resuming continues the same run.
    assert_eq!(s.run_with(2, |_| std::ops::ControlFlow::Continue(())), 2);
    assert_eq!(s.iterations(), 5);
}
