//! Exact poker hand ranking for 5, 6 or 7 cards.
//!
//! A hand's strength is a [`HandRank`]: a `u32` where a larger value beats a smaller one and
//! equal values tie. Layout: `category << 20 | five 4-bit tiebreak ranks`. The numbers are an
//! internal encoding; only their order is part of the contract.
//!
//! Correctness is the goal of this crate, validated in `tests/` against the known number of
//! distinct hands per category (all 2,598,960 five-card hands; all 133,784,560 seven-card hands
//! in an ignored test) and against an independent brute-force evaluator. Speed is measured by the
//! benchmark in `benches/` and optimised only later (M08).

use cards::{Card, CardSet, Combo};
use engine_core::{EngineError, Result};
use std::fmt;

/// Hand categories from weakest to strongest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum HandCategory {
    /// No pair.
    HighCard = 0,
    /// One pair.
    Pair = 1,
    /// Two pairs.
    TwoPair = 2,
    /// Three of a kind.
    ThreeOfAKind = 3,
    /// Five consecutive ranks (ace may be low).
    Straight = 4,
    /// Five cards of one suit.
    Flush = 5,
    /// Three of a kind plus a pair.
    FullHouse = 6,
    /// Four of a kind.
    FourOfAKind = 7,
    /// Straight in one suit (royal flush is the ace-high one).
    StraightFlush = 8,
}

impl HandCategory {
    /// All categories, weakest first.
    pub const ALL: [HandCategory; 9] = [
        HandCategory::HighCard,
        HandCategory::Pair,
        HandCategory::TwoPair,
        HandCategory::ThreeOfAKind,
        HandCategory::Straight,
        HandCategory::Flush,
        HandCategory::FullHouse,
        HandCategory::FourOfAKind,
        HandCategory::StraightFlush,
    ];

    /// Display name.
    pub const fn name(self) -> &'static str {
        match self {
            HandCategory::HighCard => "high card",
            HandCategory::Pair => "pair",
            HandCategory::TwoPair => "two pair",
            HandCategory::ThreeOfAKind => "three of a kind",
            HandCategory::Straight => "straight",
            HandCategory::Flush => "flush",
            HandCategory::FullHouse => "full house",
            HandCategory::FourOfAKind => "four of a kind",
            HandCategory::StraightFlush => "straight flush",
        }
    }
}

impl fmt::Display for HandCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Strength of a hand. Compare with `<`, `>` and `==`.
/// The default rank (0) is below every real hand; use it only as a starting value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct HandRank(u32);

impl HandRank {
    /// Raw score; only its order is meaningful.
    pub const fn value(self) -> u32 {
        self.0
    }

    /// The hand's category.
    pub fn category(self) -> HandCategory {
        HandCategory::ALL[(self.0 >> 20) as usize]
    }
}

impl fmt::Display for HandRank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({:#07x})", self.category(), self.0 & 0xF_FFFF)
    }
}

fn pack(category: HandCategory, ranks: &[u8]) -> HandRank {
    let mut score = (category as u32) << 20;
    for (i, &r) in ranks.iter().enumerate().take(5) {
        score |= u32::from(r) << (4 * (4 - i));
    }
    HandRank(score)
}

/// Highest set bit of a non-zero rank mask, as a rank value.
fn highest(mask: u16) -> u8 {
    (15 - mask.leading_zeros()) as u8
}

/// The `n` highest ranks in `mask`, descending, written into `out`; returns how many were found.
fn top_ranks(mut mask: u16, n: usize, out: &mut [u8; 5]) -> usize {
    let mut found = 0;
    while found < n && mask != 0 {
        let r = highest(mask);
        out[found] = r;
        mask &= !(1 << r);
        found += 1;
    }
    found
}

/// Top rank (0 to 12) of the best straight in a 13-bit rank mask, ace counting low as well.
fn straight_top(mask: u16) -> Option<u8> {
    let ext = (mask << 1) | ((mask >> 12) & 1); // bit 0 = ace-low, bit r+1 = rank r
    (4..=13u32)
        .rev()
        .find(|&t| (ext >> (t - 4)) & 0x1F == 0x1F)
        .map(|t| (t - 1) as u8)
}

/// Rank 5 to 7 distinct cards without validating them.
///
/// Passing duplicates or a wrong number of cards gives a meaningless result (never a panic);
/// use [`evaluate`] when the input is not already known to be valid.
///
/// A flush cannot coexist with four of a kind or a full house in 7 cards or fewer, which is why
/// a flush is returned as soon as it is found.
pub fn evaluate_valid(cards: &[Card]) -> HandRank {
    let mut counts = [0u8; 13];
    let mut suits = [0u16; 4];
    let mut all = 0u16;
    for c in cards {
        let r = c.rank().value();
        counts[r as usize] += 1;
        suits[c.suit().value() as usize] |= 1 << r;
        all |= 1 << r;
    }

    for &suit_mask in &suits {
        if suit_mask.count_ones() >= 5 {
            if let Some(top) = straight_top(suit_mask) {
                return pack(HandCategory::StraightFlush, &[top]);
            }
            let mut out = [0u8; 5];
            top_ranks(suit_mask, 5, &mut out);
            return pack(HandCategory::Flush, &out);
        }
    }

    let (mut quads, mut trips, mut pairs) = (0u16, 0u16, 0u16);
    for (r, &n) in counts.iter().enumerate() {
        match n {
            4 => quads |= 1 << r,
            3 => trips |= 1 << r,
            2 => pairs |= 1 << r,
            _ => {}
        }
    }

    if quads != 0 {
        let q = highest(quads);
        let kicker = all & !(1 << q);
        let k = if kicker != 0 { highest(kicker) } else { 0 };
        return pack(HandCategory::FourOfAKind, &[q, k]);
    }

    if trips != 0 {
        let t = highest(trips);
        let others = (trips & !(1 << t)) | pairs;
        if others != 0 {
            return pack(HandCategory::FullHouse, &[t, highest(others)]);
        }
    }

    if let Some(top) = straight_top(all) {
        return pack(HandCategory::Straight, &[top]);
    }

    let mut out = [0u8; 5];
    if trips != 0 {
        let t = highest(trips);
        out[0] = t;
        let mut kick = [0u8; 5];
        let n = top_ranks(all & !(1 << t), 2, &mut kick);
        out[1..=n].copy_from_slice(&kick[..n]);
        return pack(HandCategory::ThreeOfAKind, &out);
    }

    if pairs.count_ones() >= 2 {
        let p1 = highest(pairs);
        let p2 = highest(pairs & !(1 << p1));
        let rest = all & !(1 << p1) & !(1 << p2);
        let k = if rest != 0 { highest(rest) } else { 0 };
        return pack(HandCategory::TwoPair, &[p1, p2, k]);
    }

    if pairs != 0 {
        let p = highest(pairs);
        out[0] = p;
        let mut kick = [0u8; 5];
        let n = top_ranks(all & !(1 << p), 3, &mut kick);
        out[1..=n].copy_from_slice(&kick[..n]);
        return pack(HandCategory::Pair, &out);
    }

    top_ranks(all, 5, &mut out);
    pack(HandCategory::HighCard, &out)
}

/// Rank 5 to 7 cards, rejecting any other count and duplicate cards.
pub fn evaluate(cards: &[Card]) -> Result<HandRank> {
    if !(5..=7).contains(&cards.len()) {
        return Err(EngineError::invalid_request(format!(
            "a hand has 5 to 7 cards, got {}",
            cards.len()
        )));
    }
    CardSet::from_cards(cards)?;
    Ok(evaluate_valid(cards))
}

/// Rank a hole-card combo with a board of 3 to 5 cards, rejecting overlaps.
pub fn evaluate_with_board(hole: Combo, board: &[Card]) -> Result<HandRank> {
    if !(3..=5).contains(&board.len()) {
        return Err(EngineError::invalid_request(format!(
            "a board has 3 to 5 cards, got {}",
            board.len()
        )));
    }
    let mut all = Vec::with_capacity(7);
    all.push(hole.high());
    all.push(hole.low());
    all.extend_from_slice(board);
    evaluate(&all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(s: &str) -> HandRank {
        let cards: Vec<Card> = s.split_whitespace().map(|c| c.parse().unwrap()).collect();
        evaluate(&cards).unwrap()
    }

    fn cat(s: &str) -> HandCategory {
        rank(s).category()
    }

    #[test]
    fn categories_of_textbook_hands() {
        assert_eq!(cat("As Ks Qs Js Ts"), HandCategory::StraightFlush);
        assert_eq!(cat("9h 8h 7h 6h 5h"), HandCategory::StraightFlush);
        assert_eq!(cat("Ac Ad Ah As 2c"), HandCategory::FourOfAKind);
        assert_eq!(cat("Ac Ad Ah 2s 2c"), HandCategory::FullHouse);
        assert_eq!(cat("Ac 9c 7c 4c 2c"), HandCategory::Flush);
        assert_eq!(cat("Ac Kd Qh Js Tc"), HandCategory::Straight);
        assert_eq!(cat("Ac Ad Ah 5s 2c"), HandCategory::ThreeOfAKind);
        assert_eq!(cat("Ac Ad 5h 5s 2c"), HandCategory::TwoPair);
        assert_eq!(cat("Ac Ad 7h 5s 2c"), HandCategory::Pair);
        assert_eq!(cat("Ac Kd 7h 5s 2c"), HandCategory::HighCard);
    }

    #[test]
    fn wheel_is_the_lowest_straight_and_steel_wheel_the_lowest_straight_flush() {
        assert_eq!(cat("Ac 2d 3h 4s 5c"), HandCategory::Straight);
        assert!(rank("Ac 2d 3h 4s 5c") < rank("2c 3d 4h 5s 6c"));
        assert_eq!(cat("Ah 2h 3h 4h 5h"), HandCategory::StraightFlush);
        assert!(rank("Ah 2h 3h 4h 5h") < rank("2h 3h 4h 5h 6h"));
        assert!(rank("Ah 2h 3h 4h 5h") > rank("Ac Ad Ah As 2c"));
        // Ace-high straight beats the wheel, and the ace does not wrap around.
        assert_eq!(cat("Qc Kd Ah 2s 3c"), HandCategory::HighCard);
    }

    #[test]
    fn category_order_is_strict() {
        let ladder = [
            "Ac Kd 7h 5s 2c",
            "Ac Ad 7h 5s 2c",
            "Ac Ad 5h 5s 2c",
            "Ac Ad Ah 5s 2c",
            "Ac Kd Qh Js Tc",
            "Ac 9c 7c 4c 2c",
            "Ac Ad Ah 2s 2c",
            "Ac Ad Ah As 2c",
            "9h 8h 7h 6h 5h",
        ];
        for pair in ladder.windows(2) {
            assert!(rank(pair[0]) < rank(pair[1]), "{} < {}", pair[0], pair[1]);
        }
    }

    #[test]
    fn kickers_decide_within_a_category() {
        assert!(rank("Ac Ad Kh 5s 2c") > rank("Ac Ad Qh 5s 2c"));
        assert!(rank("Ac Ad Kh 5s 3c") > rank("Ac Ad Kh 5s 2c"));
        assert!(rank("Ac Ad Ah Ks 2c") > rank("Ac Ad Ah Qs Jc"));
        assert!(rank("Kc Kd 5h 5s Ac") > rank("Kc Kd 5h 5s Qc"));
        assert!(rank("Kc Kd 6h 6s 2c") > rank("Kc Kd 5h 5s Ac"));
        assert!(rank("Ac Ad Ah 2s 2c") > rank("Kc Kd Kh As Ac"));
        assert!(rank("Ac Kc 9c 4c 3c") > rank("Ac Kc 9c 4c 2c"));
    }

    #[test]
    fn suits_never_break_ties() {
        assert_eq!(rank("Ac Kd 7h 5s 2c"), rank("As Kc 7d 5h 2s"));
        assert_eq!(rank("Ac Ad 7h 5s 2c"), rank("Ah As 7s 5c 2d"));
    }

    #[test]
    fn seven_cards_pick_the_best_five() {
        // Flush plus a pair elsewhere.
        assert_eq!(cat("Ac 9c 7c 4c 2c Kd Kh"), HandCategory::Flush);
        // Two trips make a full house, using the lower trips as the pair.
        assert_eq!(cat("Ac Ad Ah Kc Kd Kh 2s"), HandCategory::FullHouse);
        assert_eq!(rank("Ac Ad Ah Kc Kd Kh 2s"), rank("Ac Ad Ah Kc Kd 3s 2h"));
        // Three pairs: the best two count, the third pair's rank is the kicker candidate.
        assert_eq!(rank("Ac Ad Kh Ks 5c 5d 2s"), rank("Ac Ad Kh Ks 5c 4d 2s"));
        // Quads with a trips elsewhere: the trips rank is the kicker.
        assert_eq!(rank("2c 2d 2h 2s Ac Ad Ah"), rank("2c 2d 2h 2s Ac 3d 4h"));
        // Straight flush hidden among extra cards of the same suit.
        assert_eq!(cat("9h 8h 7h 6h 5h Ah Kh"), HandCategory::StraightFlush);
        // Straight where a flush of a different shape is NOT present.
        assert_eq!(cat("9c 8d 7h 6s 5c 2c 2d"), HandCategory::Straight);
        // Six-card straight takes the highest top.
        assert_eq!(rank("9c 8d 7h 6s 5c 4c Kd"), rank("9c 8d 7h 6s 5c Kd 2s"));
    }

    #[test]
    fn board_plays_gives_a_tie() {
        let board = ["As", "Ks", "Qs", "Js", "Ts"].map(|c| c.parse::<Card>().unwrap());
        let a = evaluate_with_board("2c3d".parse().unwrap(), &board).unwrap();
        let b = evaluate_with_board("4c5d".parse().unwrap(), &board).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.category(), HandCategory::StraightFlush);
    }

    #[test]
    fn rejects_bad_input() {
        let c = |s: &str| s.parse::<Card>().unwrap();
        let four = [c("As"), c("Ks"), c("Qs"), c("Js")];
        assert!(evaluate(&four).is_err());
        let eight: Vec<Card> = Card::all().take(8).collect();
        assert!(evaluate(&eight).is_err());
        assert!(evaluate(&[c("As"), c("As"), c("Qs"), c("Js"), c("2c")]).is_err());
        assert!(
            evaluate_with_board("AsKs".parse().unwrap(), &[c("As"), c("2c"), c("3d")]).is_err()
        );
        assert!(evaluate_with_board("AsKs".parse().unwrap(), &[c("2c"), c("3d")]).is_err());
    }

    #[test]
    fn display_names_the_category() {
        assert!(rank("Ac Ad 7h 5s 2c").to_string().starts_with("pair"));
    }
}
