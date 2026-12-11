//! Compare the fast evaluator with an independent, deliberately naive one.
//!
//! The reference ranks each 5-card subset by sorting ranks into (count, rank) groups, and a
//! 7-card hand by the best of its 21 subsets. It shares no code or logic with the evaluator.

use cards::{Card, Deck};
use engine_core::EngineRng;
use hand_evaluator::evaluate_valid;
use std::cmp::Ordering;

/// (category 0..=8, tiebreak ranks) ordered lexicographically.
type Key = (u8, Vec<u8>);

fn key5(cards: &[Card]) -> Key {
    let mut ranks: Vec<u8> = cards.iter().map(|c| c.rank().value()).collect();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    let flush = cards.iter().all(|c| c.suit() == cards[0].suit());

    let mut distinct = ranks.clone();
    distinct.dedup();
    let straight_top = if distinct.len() == 5 {
        if distinct[0] - distinct[4] == 4 {
            Some(distinct[0])
        } else if distinct == [12, 3, 2, 1, 0] {
            Some(3)
        } else {
            None
        }
    } else {
        None
    };

    // Groups ordered by (size desc, rank desc).
    let mut groups: Vec<(usize, u8)> = Vec::new();
    for &r in &distinct {
        groups.push((ranks.iter().filter(|&&x| x == r).count(), r));
    }
    groups.sort_unstable_by(|a, b| b.cmp(a));
    let sizes: Vec<usize> = groups.iter().map(|g| g.0).collect();
    let order: Vec<u8> = groups.iter().map(|g| g.1).collect();

    match (straight_top, flush, sizes.as_slice()) {
        (Some(t), true, _) => (8, vec![t]),
        (_, _, [4, 1]) => (7, order),
        (_, _, [3, 2]) => (6, order),
        (_, true, _) => (5, order),
        (Some(t), false, _) => (4, vec![t]),
        (_, _, [3, 1, 1]) => (3, order),
        (_, _, [2, 2, 1]) => (2, order),
        (_, _, [2, 1, 1, 1]) => (1, order),
        _ => (0, order),
    }
}

fn best_key(cards: &[Card]) -> Key {
    let n = cards.len();
    let mut best: Option<Key> = None;
    // Drop every pair of cards (for 7 cards) or single card (for 6), or none (for 5).
    let drops: Vec<Vec<usize>> = match n {
        5 => vec![vec![]],
        6 => (0..6).map(|i| vec![i]).collect(),
        _ => (0..7)
            .flat_map(|i| (i + 1..7).map(move |j| vec![i, j]))
            .collect(),
    };
    for drop in drops {
        let subset: Vec<Card> = cards
            .iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(_, &c)| c)
            .collect();
        let k = key5(&subset);
        best = Some(match best {
            Some(b) if b >= k => b,
            _ => k,
        });
    }
    best.unwrap_or((0, Vec::new()))
}

#[test]
fn fast_evaluator_agrees_with_the_naive_reference_on_random_hands() {
    let mut rng = EngineRng::stream(7, "reference");
    let mut deck = Deck::new();
    for round in 0..30_000 {
        deck.shuffle(&mut rng);
        let n = [5usize, 6, 7][round % 3];
        let a: Vec<Card> = deck.remaining()[..n].to_vec();
        let b: Vec<Card> = deck.remaining()[n..2 * n].to_vec();

        let (ka, kb) = (best_key(&a), best_key(&b));
        let (fa, fb) = (evaluate_valid(&a), evaluate_valid(&b));
        assert_eq!(
            usize::from(ka.0),
            fa.category() as usize,
            "category of {a:?}"
        );
        let expected: Ordering = ka.cmp(&kb);
        assert_eq!(fa.cmp(&fb), expected, "order of {a:?} vs {b:?}");
    }
}

#[test]
fn order_is_independent_of_card_order() {
    let mut rng = EngineRng::stream(8, "permute");
    let mut deck = Deck::new();
    for _ in 0..5_000 {
        deck.shuffle(&mut rng);
        let mut hand: Vec<Card> = deck.remaining()[..7].to_vec();
        let before = evaluate_valid(&hand);
        rng.shuffle(&mut hand);
        assert_eq!(evaluate_valid(&hand), before);
    }
}
