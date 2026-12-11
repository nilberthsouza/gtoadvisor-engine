//! The evaluator must reproduce the known number of hands per category.
//!
//! Five-card numbers are the classic ones (2,598,960 hands, 7,462 distinct strengths). The
//! seven-card enumeration takes a while and runs with:
//! `cargo test -p hand-evaluator --release -- --ignored`

use cards::Card;
use hand_evaluator::{evaluate_valid, HandCategory};
use std::collections::HashSet;

fn category_index(c: HandCategory) -> usize {
    c as usize
}

#[test]
fn five_card_category_counts_and_distinct_strengths() {
    let deck: Vec<Card> = Card::all().collect();
    let mut counts = [0u64; 9];
    let mut distinct: Vec<HashSet<u32>> = (0..9).map(|_| HashSet::new()).collect();
    let mut total = 0u64;
    for a in 0..48 {
        for b in a + 1..49 {
            for c in b + 1..50 {
                for d in c + 1..51 {
                    for e in d + 1..52 {
                        let rank = evaluate_valid(&[deck[a], deck[b], deck[c], deck[d], deck[e]]);
                        let i = category_index(rank.category());
                        counts[i] += 1;
                        distinct[i].insert(rank.value());
                        total += 1;
                    }
                }
            }
        }
    }
    assert_eq!(total, 2_598_960);
    // High card, pair, two pair, trips, straight, flush, full house, quads, straight flush.
    assert_eq!(
        counts,
        [1_302_540, 1_098_240, 123_552, 54_912, 10_200, 5_108, 3_744, 624, 40]
    );
    let distinct_counts: Vec<usize> = distinct.iter().map(HashSet::len).collect();
    assert_eq!(
        distinct_counts,
        [1277, 2860, 858, 858, 10, 1277, 156, 156, 10]
    );
    assert_eq!(distinct_counts.iter().sum::<usize>(), 7462);
}

#[test]
#[ignore = "enumerates 133,784,560 hands; run with --release -- --ignored"]
fn seven_card_category_counts() {
    let deck: Vec<Card> = Card::all().collect();
    let mut counts = [0u64; 9];
    let mut hand = [deck[0]; 7];
    for a in 0..46 {
        hand[0] = deck[a];
        for b in a + 1..47 {
            hand[1] = deck[b];
            for c in b + 1..48 {
                hand[2] = deck[c];
                for d in c + 1..49 {
                    hand[3] = deck[d];
                    for e in d + 1..50 {
                        hand[4] = deck[e];
                        for f in e + 1..51 {
                            hand[5] = deck[f];
                            for &last in &deck[f + 1..] {
                                hand[6] = last;
                                counts[category_index(evaluate_valid(&hand).category())] += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(counts.iter().sum::<u64>(), 133_784_560);
    assert_eq!(
        counts,
        [
            23_294_460, 58_627_800, 31_433_400, 6_461_620, 6_180_020, 4_047_644, 3_473_184,
            224_848, 41_584
        ]
    );
}
