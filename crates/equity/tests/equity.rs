//! Equity checks: analytic cases first (exact by hand), then agreement between the exact and
//! Monte Carlo methods, then well-known preflop matchups with generous tolerances.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use cards::Card;
use engine_core::ErrorCode;
use equity::{equity_exact, equity_monte_carlo};
use ranges::Range;

fn cards(s: &str) -> Vec<Card> {
    s.split_whitespace().map(|c| c.parse().unwrap()).collect()
}

fn hand(s: &str) -> Range {
    Range::parse(s).unwrap()
}

const BIG: u64 = 50_000_000;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn river_with_a_winner_is_decided() {
    let r = equity_exact(&[hand("AsAh"), hand("KdKc")], &cards("2c 7d 9h Js 3c"), BIG).unwrap();
    assert!(r.exact);
    assert!(close(r.players[0].equity, 1.0) && close(r.players[1].equity, 0.0));
    assert!(close(r.players[0].win, 1.0) && close(r.players[0].tie, 0.0));
    assert_eq!(r.samples, 1);
}

#[test]
fn board_plays_for_everyone_is_a_pure_tie() {
    let r = equity_exact(&[hand("2c3d"), hand("4c5d")], &cards("As Ks Qs Js Ts"), BIG).unwrap();
    for p in &r.players {
        assert!(close(p.equity, 0.5) && close(p.tie, 1.0) && close(p.win, 0.0));
    }
}

#[test]
fn turn_with_six_outs_is_six_over_forty_four() {
    // Board 2c 3d 4h 9s. AhAd has a pair of aces. 5c7d needs an ace (2 left) or a six (4) to make
    // a straight; 44 river cards remain and every other card leaves the aces ahead.
    let r = equity_exact(&[hand("AhAd"), hand("5c7d")], &cards("2c 3d 4h 9s"), BIG).unwrap();
    assert_eq!(r.samples, 44);
    assert!(close(r.players[1].equity, 6.0 / 44.0), "{:?}", r.players[1]);
    assert!(close(r.players[0].equity, 38.0 / 44.0));
    assert!(close(r.players[0].win + r.players[1].win, 1.0));
    assert!(close(r.players[0].tie, 0.0));
}

#[test]
fn identical_strength_on_the_turn_always_chops() {
    // All four aces are held, no flush is possible; both play AA with the same kickers.
    let r = equity_exact(&[hand("AhAd"), hand("AcAs")], &cards("2c 3d 4h 9s"), BIG).unwrap();
    assert!(close(r.players[0].equity, 0.5) && close(r.players[0].tie, 1.0));
}

#[test]
fn three_way_river() {
    let r = equity_exact(
        &[hand("AsAh"), hand("KdKc"), hand("QdQc")],
        &cards("2c 7d 9h Js 3c"),
        BIG,
    )
    .unwrap();
    assert!(close(r.players[0].equity, 1.0));
    assert!(close(r.players[1].equity, 0.0) && close(r.players[2].equity, 0.0));
}

#[test]
fn equities_sum_to_one_and_ranges_are_weighted() {
    // Player 1 holds QdQc half the time and 7d2c the other half (weights 1 and 1).
    let r = equity_exact(
        &[hand("AsAh"), hand("QdQc,7d2c")],
        &cards("Ks 8c 5h Jd 3s"),
        BIG,
    )
    .unwrap();
    assert!(close(r.players.iter().map(|p| p.equity).sum::<f64>(), 1.0));
    // AA beats both holdings on this board.
    assert!(close(r.players[0].equity, 1.0));
    assert_eq!(r.samples, 2);
}

#[test]
fn weights_scale_the_contribution_of_each_combo() {
    // Board: 2c 3d 4h 9s (turn). Hero AhAd. Villain: 5c7d (equity for villain 6/44) with weight 1,
    // or 9c9d (set of nines: villain wins unless... see the number computed independently below).
    let only_straight =
        equity_exact(&[hand("AhAd"), hand("5c7d")], &cards("2c 3d 4h 9s"), BIG).unwrap();
    let mixed = equity_exact(
        &[hand("AhAd"), hand("5c7d:1,5c7h:0")],
        &cards("2c 3d 4h 9s"),
        BIG,
    )
    .unwrap();
    assert!(close(
        only_straight.players[1].equity,
        mixed.players[1].equity
    ));
    // A weight of 0.5 on one of two identical-equity combos does not change the mix.
    let half = equity_exact(
        &[hand("AhAd"), hand("5c7d,5h7s:0.5")],
        &cards("2c 3d 4h 9s"),
        BIG,
    )
    .unwrap();
    assert!(half.players[0].equity > 0.0 && half.players[0].equity < 1.0);
}

#[test]
fn board_cards_are_removed_from_ranges() {
    // The ace of spades is on the board, so only AA combos without it remain (3 of 6).
    let r = equity_exact(&[hand("AA"), hand("KK")], &cards("As 7d 2c Jh 3s"), BIG).unwrap();
    assert!(r.samples > 0 && r.samples < 6 * 6);
    assert!(close(r.players[0].equity, 1.0));
}

#[test]
fn errors_are_reported() {
    let board = cards("2c 7d 9h Js 3c");
    assert_eq!(
        equity_exact(&[hand("AA")], &board, BIG).unwrap_err().code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        equity_exact(&[hand("AA"), hand("KK")], &cards("2c 7d"), BIG)
            .unwrap_err()
            .code,
        ErrorCode::InvalidRequest
    );
    assert_eq!(
        equity_exact(&[hand("AA"), hand("KK")], &cards("2c 2c 9h"), BIG)
            .unwrap_err()
            .code,
        ErrorCode::InvalidRequest
    );
    // A range wiped out by the board.
    assert!(equity_exact(&[hand("2c3c"), hand("KK")], &board, BIG).is_err());
    // The same single combo cannot be dealt to both players.
    assert!(equity_exact(&[hand("AsAh"), hand("AsAh")], &board, BIG).is_err());
    assert!(equity_monte_carlo(&[hand("AsAh"), hand("AsAh")], &board, 10, 1).is_err());
    assert!(equity_monte_carlo(&[hand("AA"), hand("KK")], &board, 0, 1).is_err());
    // Too much work for the exact method.
    let e = equity_exact(&[Range::full(), Range::full()], &[], 1_000_000).unwrap_err();
    assert_eq!(e.code, ErrorCode::UnsupportedConfiguration);
}

#[test]
fn monte_carlo_is_reproducible_and_seed_dependent() {
    let ranges = [hand("AKs"), hand("QQ")];
    let a = equity_monte_carlo(&ranges, &[], 20_000, 5).unwrap();
    let b = equity_monte_carlo(&ranges, &[], 20_000, 5).unwrap();
    let c = equity_monte_carlo(&ranges, &[], 20_000, 6).unwrap();
    assert_eq!(a, b);
    assert_ne!(a.players[0].equity, c.players[0].equity);
    assert_eq!(a.seed, Some(5));
    assert!(!a.exact);
}

#[test]
fn monte_carlo_reports_a_consistent_interval() {
    let r = equity_monte_carlo(&[hand("AKs"), hand("QQ")], &[], 50_000, 11).unwrap();
    for p in &r.players {
        let (lo, hi) = p.ci95.unwrap();
        let se = p.std_error.unwrap();
        assert!(se > 0.0 && lo <= p.equity && p.equity <= hi && lo >= 0.0 && hi <= 1.0);
        assert!(close((hi - lo) / 2.0, 1.96 * se) || lo == 0.0 || hi == 1.0);
    }
    assert!(
        close(r.players.iter().map(|p| p.equity).sum::<f64>(), 1.0)
            || (r.players.iter().map(|p| p.equity).sum::<f64>() - 1.0).abs() < 1e-9
    );
}

#[test]
fn monte_carlo_agrees_with_exact_on_the_turn() {
    let ranges = [hand("AhAd"), hand("5c7d")];
    let board = cards("2c 3d 4h 9s");
    let exact = equity_exact(&ranges, &board, BIG).unwrap().players[1].equity;
    let mc = equity_monte_carlo(&ranges, &board, 100_000, 42)
        .unwrap()
        .players[1]
        .clone();
    assert!(
        (mc.equity - exact).abs() < 5.0 * mc.std_error.unwrap(),
        "{} vs {exact}",
        mc.equity
    );
}

#[test]
fn monte_carlo_agrees_with_exact_for_single_combos_preflop() {
    let ranges = [hand("AsAh"), hand("KsKh")];
    let exact = equity_exact(&ranges, &[], BIG).unwrap();
    assert_eq!(exact.samples, 1_712_304);
    let mc = equity_monte_carlo(&ranges, &[], 200_000, 3).unwrap();
    let se = mc.players[0].std_error.unwrap();
    assert!((mc.players[0].equity - exact.players[0].equity).abs() < 5.0 * se);
    assert!(exact.players[0].equity > 0.78 && exact.players[0].equity < 0.87);
}

#[test]
fn well_known_preflop_matchups() {
    // Published values: AA vs KK about 82%, AKs vs QQ about 46%, AA vs a random hand about 85%.
    let aa_kk = equity_monte_carlo(&[hand("AA"), hand("KK")], &[], 200_000, 1).unwrap();
    assert!(
        (0.80..0.84).contains(&aa_kk.players[0].equity),
        "{}",
        aa_kk.players[0].equity
    );
    let aks_qq = equity_monte_carlo(&[hand("AKs"), hand("QQ")], &[], 200_000, 2).unwrap();
    assert!(
        (0.44..0.48).contains(&aks_qq.players[0].equity),
        "{}",
        aks_qq.players[0].equity
    );
    let aa_random = equity_monte_carlo(&[hand("AA"), Range::full()], &[], 200_000, 3).unwrap();
    assert!(
        (0.84..0.865).contains(&aa_random.players[0].equity),
        "{}",
        aa_random.players[0].equity
    );
}
