//! Slice a: class matchup counts and the class equity estimator.

use cards::{HandClass, NUM_CLASSES, NUM_COMBOS};
use preflop_solver::{pair_equity, EquityMatrix, Matchups};

fn index(name: &str) -> usize {
    let found = HandClass::all().find(|c| class_name(*c) == name);
    assert!(found.is_some(), "no class {name}");
    found.map_or(0, HandClass::index)
}

fn class_name(c: HandClass) -> String {
    let suffix = match c.kind() {
        cards::ClassKind::Pair => "",
        cards::ClassKind::Suited => "s",
        cards::ClassKind::Offsuit => "o",
    };
    format!("{}{}{}", rank_char(c.high()), rank_char(c.low()), suffix)
}

fn rank_char(r: cards::Rank) -> char {
    "23456789TJQKA"
        .chars()
        .nth(usize::from(r.value()))
        .unwrap_or('?')
}

#[test]
fn ordered_combo_pairs_add_up_to_every_deal() {
    let m = Matchups::new();
    // Each combo leaves C(50, 2) = 1225 combos that share none of its cards.
    assert_eq!(m.total(), (NUM_COMBOS * 1225) as u64);
}

#[test]
fn counts_are_symmetric() {
    let m = Matchups::new();
    for i in 0..NUM_CLASSES {
        for j in 0..NUM_CLASSES {
            assert_eq!(m.count(i, j), m.count(j, i), "{i} {j}");
        }
    }
}

#[test]
fn counts_match_hand_calculation() {
    let m = Matchups::new();
    let (aa, kk, aks, ako) = (index("AA"), index("KK"), index("AKs"), index("AKo"));
    // Two aces can be dealt disjointly only as the complementary pair: 6 ordered pairs.
    assert_eq!(m.count(aa, aa), 6);
    assert_eq!(m.count(aa, kk), 36);
    // AKs against AKs: same suit twice is impossible, so 4 x 3.
    assert_eq!(m.count(aks, aks), 12);
    // AA against AKs: each AKs combo shares an ace with 3 of the 6 AA combos.
    assert_eq!(m.count(aa, aks), 4 * 3);
    assert!(m.count(aa, ako) > 0);
}

#[test]
fn aces_beat_kings_about_eighty_two_percent() {
    let (aa, kk) = (index("AA"), index("KK"));
    let e = pair_equity(aa, kk, 20_000, 7);
    assert!(e.is_some());
    let e = e.map_or(0.0, |e| e.equity);
    assert!((e - 0.82).abs() < 0.02, "AA vs KK = {e}");
}

#[test]
fn ace_king_suited_is_a_small_underdog_to_queens() {
    let (aks, qq) = (index("AKs"), index("QQ"));
    let e = pair_equity(aks, qq, 20_000, 11).map_or(0.0, |e| e.equity);
    assert!((e - 0.46).abs() < 0.03, "AKs vs QQ = {e}");
}

#[test]
fn estimate_reports_samples_and_a_small_standard_error() {
    let (aa, kk) = (index("AA"), index("KK"));
    let e = pair_equity(aa, kk, 5_000, 3);
    assert!(e.is_some());
    if let Some(e) = e {
        assert_eq!(e.samples, 5_000);
        assert!(e.std_error > 0.0 && e.std_error < 0.01, "{}", e.std_error);
    }
}

#[test]
fn same_seed_same_result_other_seed_other_result() {
    let (a, b) = (index("JTs"), index("A5o"));
    let x = pair_equity(a, b, 1_000, 1);
    assert_eq!(x, pair_equity(a, b, 1_000, 1));
    assert_ne!(x, pair_equity(a, b, 1_000, 2));
}

#[test]
fn a_pair_with_no_disjoint_deal_has_no_equity() {
    // Every class can meet itself or another, so none is empty; the estimator must still refuse
    // zero samples instead of dividing by zero.
    let aa = index("AA");
    assert!(pair_equity(aa, aa, 0, 1).is_none());
}

#[test]
fn matrix_is_complementary_and_deterministic() {
    let first = EquityMatrix::compute(30, 5);
    let second = EquityMatrix::compute(30, 5);
    assert_eq!(first, second);
    for i in 0..NUM_CLASSES {
        for j in 0..NUM_CLASSES {
            let sum = first.get(i, j) + first.get(j, i);
            assert!((sum - 1.0).abs() < 1e-12, "{i} {j}: {sum}");
        }
    }
    assert_eq!(first.samples_per_pair(), 30);
    assert_eq!(first.seed(), 5);
}
