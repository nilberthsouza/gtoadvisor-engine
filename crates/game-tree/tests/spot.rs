//! Suit isomorphism, run-out sampling, card removal in ranges and showdowns.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use cards::{Card, Combo};
use game_tree::{showdown_winner, Coverage, Isomorphism, Side, SpotRanges};
use ranges::Range;

fn board(text: &str) -> Vec<Card> {
    text.split(' ').map(|c| c.parse().unwrap()).collect()
}

fn range(text: &str) -> Range {
    Range::parse(text).unwrap()
}

fn symmetric() -> Isomorphism {
    Isomorphism::new(&Range::full(), &range("QQ+,AKs"))
}

#[test]
fn full_coverage_stands_for_every_card() {
    for text in ["As 7d 2c", "As 7s 2s", "As Ad 2c", "As 7s 2c Kh"] {
        let cards = board(text);
        let deals = symmetric().deals(&cards, Coverage::Full).unwrap();
        assert_eq!(deals.total, 52 - cards.len() as u32, "{text}");
        assert_eq!(deals.covered, deals.total, "{text}");
        assert!(deals.deals.iter().all(|d| !cards.contains(&d.card)));
    }
}

#[test]
fn monotone_flops_collapse_the_three_other_suits() {
    // Spades stay apart (10 ranks left); clubs, diamonds and hearts are one group per rank.
    let deals = symmetric()
        .deals(&board("As 7s 2s"), Coverage::Full)
        .unwrap();
    assert_eq!(deals.deals.len(), 10 + 13);
    assert_eq!(deals.deals.iter().filter(|d| d.weight == 3).count(), 13);
}

#[test]
fn a_rainbow_flop_only_merges_the_missing_suit_with_nothing() {
    // Every suit of As 7d 2c differs from the others, and hearts is the only free one.
    let deals = symmetric()
        .deals(&board("As 7d 2c"), Coverage::Full)
        .unwrap();
    assert_eq!(deals.deals.len(), 49);
}

#[test]
fn a_range_that_prefers_a_suit_blocks_the_merge() {
    let iso = Isomorphism::new(&range("AhKh"), &Range::full());
    let deals = iso.deals(&board("As 7s 2s"), Coverage::Full).unwrap();
    // Only clubs and diamonds can still be swapped.
    assert_eq!(deals.deals.len(), 10 + 13 + 13);
}

#[test]
fn sampling_declares_what_it_covers() {
    let coverage = Coverage::Sampled { cards: 8, seed: 5 };
    let cards = board("As 7d 2c");
    let a = symmetric().deals(&cards, coverage).unwrap();
    assert_eq!((a.deals.len(), a.covered, a.total), (8, 8, 49));
    assert_eq!(a, symmetric().deals(&cards, coverage).unwrap());
    let too_many = Coverage::Sampled { cards: 50, seed: 5 };
    assert!(symmetric().deals(&cards, too_many).is_err());
    assert!(symmetric().deals(&board("As 7d"), coverage).is_err());
}

#[test]
fn the_board_is_removed_from_both_ranges() {
    let cards = board("As 7d 2c");
    let spot = SpotRanges::new(&range("AA"), &range("KK"), &cards).unwrap();
    assert_eq!(spot.reach(Side::Oop).len(), 3);
    assert_eq!(spot.reach(Side::Ip).len(), 6);
    assert_eq!(spot.compatible_weight(), 18.0);
    let after = spot.deal("Ah".parse().unwrap());
    assert_eq!(after.reach(Side::Oop).len(), 1);
}

#[test]
fn compatible_weight_matches_a_direct_count() {
    let cards = board("As 7d 2c");
    let spot = SpotRanges::new(&range("AK,QQ:0.5,76s"), &range("AQ,KK,QQ"), &cards).unwrap();
    let mut direct = 0.0;
    for (a, wa) in spot.reach(Side::Oop) {
        for (b, wb) in spot.reach(Side::Ip) {
            if !a.cards().intersects(b.cards()) {
                direct += wa * wb;
            }
        }
    }
    assert!((spot.compatible_weight() - direct).abs() < 1e-9);
}

#[test]
fn ranges_that_cannot_meet_are_refused() {
    let cards = board("As 7d 2c");
    assert!(SpotRanges::new(&range("AsKs"), &range("QQ"), &cards).is_err());
    assert!(SpotRanges::new(&range("KhQh"), &range("KhQh"), &cards).is_err());
}

#[test]
fn class_weights_expand_to_combos() {
    let mut weights = vec![0.0; cards::NUM_CLASSES];
    weights[12] = 0.5;
    assert_eq!(
        Range::from_class_weights(&weights).unwrap(),
        range("AA:0.5")
    );
    assert!(Range::from_class_weights(&[1.0]).is_err());
}

#[test]
fn showdowns_are_decided_by_the_evaluator() {
    let cards = board("As 7d 2c 9h 3s");
    let hand = |t: &str| t.parse::<Combo>().unwrap();
    let win = |a: &str, b: &str| showdown_winner(hand(a), hand(b), &cards).unwrap();
    assert_eq!(win("AhKd", "KsKc"), Some(Side::Oop));
    assert_eq!(win("KsKc", "AhKd"), Some(Side::Ip));
    assert_eq!(win("KsQc", "KhQd"), None);
    assert!(showdown_winner(hand("AhKd"), hand("AhQd"), &cards).is_err());
}
