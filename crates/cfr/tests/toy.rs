//! Acceptance tests for M05: toy games with known solutions are the oracles for the solver.
//!
//! Kuhn poker has a closed-form family of equilibria (Kuhn 1950): the first player bets the
//! worst card with probability `a` in `[0, 1/3]`, always checks the middle card first and calls
//! a bet with it with probability `a + 1/3`, and bets the best card with probability `3a`. The
//! game value for the first player is `-1/18` whatever `a` is. Leduc's value is the commonly
//! cited `-0.0856` for the first player (ante 1, bets 2 and 4, two raises per round).

use cfr::games::{Kuhn, Leduc};
use cfr::{best_response_value, expected_value, exploitability, Game, Solver, Strategy, Variant};

const KUHN_VALUE: f64 = -1.0 / 18.0;
const LEDUC_VALUE: f64 = -0.0856;

fn solve<G: Game>(game: G, variant: Variant, iterations: u64) -> (Solver<G>, Strategy) {
    let mut solver = Solver::new(game, variant);
    solver.run(iterations);
    let average = solver.average_strategy();
    (solver, average)
}

fn prob(strategy: &Strategy, key: &str, action: usize, actions: usize) -> f64 {
    strategy.probabilities(key, actions)[action]
}

#[test]
fn uniform_strategy_is_exploitable_and_solving_reduces_it() {
    let uniform = Strategy::new();
    let before = exploitability(&Kuhn, &uniform);
    assert!(
        before > 0.1,
        "uniform Kuhn should be clearly exploitable: {before}"
    );

    let (_, average) = solve(Kuhn, Variant::CfrPlus, 2000);
    let after = exploitability(&Kuhn, &average);
    assert!(after < before / 10.0, "exploitability {before} -> {after}");
}

#[test]
fn kuhn_value_is_minus_one_eighteenth_for_every_variant() {
    for variant in [Variant::Cfr, Variant::CfrPlus, Variant::dcfr()] {
        let (_, average) = solve(Kuhn, variant, 20_000);
        let value = expected_value(&Kuhn, &average, 0);
        assert!(
            (value - KUHN_VALUE).abs() < 0.01,
            "{variant:?}: value {value} vs {KUHN_VALUE}"
        );
        let other = expected_value(&Kuhn, &average, 1);
        assert!((value + other).abs() < 1e-9, "zero-sum: {value} + {other}");
    }
}

#[test]
fn kuhn_exploitability_is_small_for_every_variant() {
    for variant in [Variant::Cfr, Variant::CfrPlus, Variant::dcfr()] {
        let (_, average) = solve(Kuhn, variant, 20_000);
        let e = exploitability(&Kuhn, &average);
        assert!(e < 0.01, "{variant:?}: exploitability {e}");
    }
}

#[test]
fn kuhn_strategy_lies_in_the_known_equilibrium_family() {
    let (_, average) = solve(Kuhn, Variant::CfrPlus, 50_000);
    // Information set keys: private card (0 = J, 1 = Q, 2 = K) then the history, p = pass, b = bet.
    let a = prob(&average, "0", 1, 2); // J: bet
    let k = prob(&average, "2", 1, 2); // K: bet
    let q_call = prob(&average, "1pb", 1, 2); // Q: call after check-bet
    assert!((0.0..=1.0 / 3.0 + 0.02).contains(&a), "bet with J = {a}");
    assert!(
        (k - 3.0 * a).abs() < 0.05,
        "bet with K = {k}, 3a = {}",
        3.0 * a
    );
    assert!((q_call - (a + 1.0 / 3.0)).abs() < 0.05, "Q call = {q_call}");
    // Fixed points of every equilibrium: Q checks first, J always folds to a bet, K always calls.
    assert!(prob(&average, "1", 1, 2) < 0.05, "Q must check first");
    assert!(prob(&average, "0b", 1, 2) < 0.05, "J must fold to a bet");
    assert!(prob(&average, "2b", 1, 2) > 0.95, "K must call a bet");
}

#[test]
fn average_strategy_is_normalised_in_every_game() {
    let (_, kuhn) = solve(Kuhn, Variant::Cfr, 500);
    let (_, leduc) = solve(Leduc, Variant::CfrPlus, 50);
    for strategy in [&kuhn, &leduc] {
        assert!(!strategy.is_empty());
        for (key, probs) in strategy.iter() {
            let sum: f64 = probs.iter().sum();
            assert!((sum - 1.0).abs() < 1e-6, "{key}: sums to {sum}");
            assert!(
                probs.iter().all(|p| (0.0..=1.0).contains(p)),
                "{key}: {probs:?}"
            );
        }
    }
}

#[test]
fn information_set_counts_match_the_games() {
    let (_, kuhn) = solve(Kuhn, Variant::Cfr, 10);
    assert_eq!(kuhn.len(), 12, "Kuhn has 12 information sets");
    let (_, leduc) = solve(Leduc, Variant::Cfr, 10);
    // Counted by hand: round one has 6 open histories x 3 cards = 18; round two has 5 non-fold
    // round-one endings x 6 open histories x 3 board ranks x 3 cards = 270. Suits are ignored.
    assert_eq!(leduc.len(), 288, "Leduc information sets with ranks only");
}

#[test]
fn same_game_and_variant_give_identical_results() {
    for variant in [Variant::Cfr, Variant::CfrPlus, Variant::dcfr()] {
        let (first, a) = solve(Kuhn, variant, 300);
        let (second, b) = solve(Kuhn, variant, 300);
        assert_eq!(a, b, "{variant:?}");
        assert_eq!(first.iterations(), second.iterations());
        assert_eq!(first.current_strategy(), second.current_strategy());
    }
}

#[test]
fn best_response_value_is_at_least_the_game_value() {
    let (_, average) = solve(Kuhn, Variant::CfrPlus, 1000);
    // A best response can only do at least as well as the strategy being responded to.
    let br0 = best_response_value(&Kuhn, &average, 0);
    let br1 = best_response_value(&Kuhn, &average, 1);
    assert!(br0 >= KUHN_VALUE - 1e-9, "br0 = {br0}");
    assert!(br1 >= -KUHN_VALUE - 1e-9, "br1 = {br1}");
    assert!((exploitability(&Kuhn, &average) - (br0 + br1) / 2.0).abs() < 1e-12);
}

#[test]
fn leduc_converges_to_the_reference_value() {
    let (_, average) = solve(Leduc, Variant::CfrPlus, 1000);
    let e = exploitability(&Leduc, &average);
    assert!(e < 0.1, "Leduc exploitability after 1000 iterations: {e}");
    let value = expected_value(&Leduc, &average, 0);
    assert!(
        (value - LEDUC_VALUE).abs() < 0.05,
        "Leduc value {value} vs {LEDUC_VALUE}"
    );
}

#[test]
fn leduc_exploitability_falls_as_iterations_grow() {
    let mut solver = Solver::new(Leduc, Variant::CfrPlus);
    solver.run(50);
    let early = exploitability(&Leduc, &solver.average_strategy());
    solver.run(450);
    let late = exploitability(&Leduc, &solver.average_strategy());
    assert!(late < early, "{early} -> {late}");
}
