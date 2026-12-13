//! River games with known solutions: a polarised bettor in position against a bluff-catcher.
//!
//! Board 2c 3d 7h 8s Kc. IP holds aces (value) or jack-ten (air) in equal amounts, OOP holds
//! queens. With pot P and bet B, IP bets all value and bluffs `B / (P + B)` as often as it bets
//! value, and OOP calls `P / (P + B)` of the time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use cfr::Variant;
use common::{config, solver};
use game_tree::Step;
use poker_core::Action;
use postflop_solver::{NodeStrategy, PostflopSolver};

const BOARD: &str = "2c 3d 7h 8s Kc";
/// Aces: 6 combos. Offsuit jack-ten: 12 combos at half weight, also 6.
const IP: &str = "AA,JTo:0.5";

fn solved(fraction: f64) -> PostflopSolver {
    let mut s = solver(&config(BOARD, fraction, 100_000), "QQ", IP, Variant::dcfr());
    s.run(2000);
    s
}

/// Mean probability of `action` over the hands whose class starts with `rank`.
fn frequency(node: &NodeStrategy, rank: char, action: Action) -> f64 {
    let a = node.actions.iter().position(|&x| x == action).unwrap();
    let picked: Vec<f64> = node
        .frequencies
        .iter()
        .filter(|(combo, _)| combo.to_string().starts_with(rank))
        .map(|(_, p)| p[a])
        .collect();
    picked.iter().sum::<f64>() / picked.len() as f64
}

fn check(fraction: f64, bluff: f64, call: f64, ip_value: f64) {
    let s = solved(fraction);
    let bet = Action::Bet((10_000.0 * fraction) as u64);
    let evaluation = s.evaluation();
    assert!(
        evaluation.exploitability_pct_of_pot() < 0.2,
        "{evaluation:?}"
    );
    assert!(
        (evaluation.value[1] - ip_value).abs() < 30.0,
        "{evaluation:?}"
    );
    assert!((evaluation.value[0] + evaluation.value[1] - 10_000.0).abs() < 1e-3);

    let checked = [Step::Action(Action::Check)];
    let root = s.strategy_at(&[], false).unwrap();
    assert!(frequency(&root, 'Q', Action::Check) > 0.99);
    let ip = s.strategy_at(&checked, false).unwrap();
    assert!(frequency(&ip, 'A', bet) > 0.99);
    let bluffed = frequency(&ip, 'J', bet);
    assert!((bluffed - bluff).abs() < 0.03, "bluffs {bluffed}");
    let facing = [checked[0], Step::Action(bet)];
    let called = frequency(&s.strategy_at(&facing, false).unwrap(), 'Q', Action::Call);
    assert!((called - call).abs() < 0.03, "calls {called}");
}

#[test]
fn pot_sized_bet() {
    // Half the air bluffs; OOP calls half; IP wins 0.5 * (10 + 5) bb.
    check(1.0, 0.5, 0.5, 7500.0);
}

#[test]
fn half_pot_bet() {
    // A third of the air bluffs; OOP calls two thirds; IP wins 0.5 * (10 + 10/3) bb.
    check(0.5, 1.0 / 3.0, 2.0 / 3.0, 6666.7);
}

#[test]
fn action_values_show_the_indifference() {
    let s = solved(1.0);
    let facing = [
        Step::Action(Action::Check),
        Step::Action(Action::Bet(10_000)),
    ];
    let node = s.strategy_at(&facing, true).unwrap();
    let ev = node.ev.unwrap();
    assert_eq!(ev.len(), node.frequencies.len());
    let fold = node
        .actions
        .iter()
        .position(|&a| a == Action::Fold)
        .unwrap();
    let call = node
        .actions
        .iter()
        .position(|&a| a == Action::Call)
        .unwrap();
    for (combo, values) in ev {
        assert!(values[fold].abs() < 1e-6, "{combo} {values:?}");
        assert!(values[call].abs() < 300.0, "{combo} {values:?}");
    }
    assert!(s.strategy_at(&facing, false).unwrap().ev.is_none());
}
