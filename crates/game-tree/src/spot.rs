//! The two ranges of a postflop spot, with card removal, and who wins at showdown.

use crate::Side;
use cards::{Card, CardSet, Combo};
use engine_core::{EngineError, Result};
use hand_evaluator::evaluate_with_board;
use ranges::Range;
use std::cmp::Ordering;

/// Weights of OOP and IP. Combos that use a board card have weight zero.
#[derive(Debug, Clone, PartialEq)]
pub struct SpotRanges {
    ranges: [Range; 2],
}

impl SpotRanges {
    /// Remove the board from both ranges. Refuses a range left empty, and ranges that can never
    /// be dealt together.
    pub fn new(oop: &Range, ip: &Range, board: &[Card]) -> Result<SpotRanges> {
        let dead = CardSet::from_cards(board)?;
        let spot = SpotRanges {
            ranges: [oop.without(dead), ip.without(dead)],
        };
        for (side, range) in ["OOP", "IP"].iter().zip(&spot.ranges) {
            if range.is_empty() {
                return Err(EngineError::invalid_request(format!(
                    "the range of {side} has no combo left on this board"
                )));
            }
        }
        if spot.compatible_weight() <= 0.0 {
            return Err(EngineError::invalid_request(
                "the two ranges can never be dealt together",
            ));
        }
        Ok(spot)
    }

    /// Range of one player.
    pub fn range(&self, side: Side) -> &Range {
        &self.ranges[side.index()]
    }

    /// Combos of one player with their initial reach (the range weight), in index order.
    pub fn reach(&self, side: Side) -> Vec<(Combo, f64)> {
        self.range(side).combos().collect()
    }

    /// The ranges after `card` comes: combos holding it are gone. The result may have no
    /// possible deal left.
    pub fn deal(&self, card: Card) -> SpotRanges {
        let mut dead = CardSet::EMPTY;
        dead.insert(card);
        SpotRanges {
            ranges: [self.ranges[0].without(dead), self.ranges[1].without(dead)],
        }
    }

    /// Sum of `w_oop * w_ip` over every pair of combos that share no card.
    pub fn compatible_weight(&self) -> f64 {
        let ip = &self.ranges[1];
        let mut by_card = [0.0f64; 52];
        let mut total = 0.0;
        for (combo, w) in ip.combos() {
            total += w;
            by_card[usize::from(combo.high().id())] += w;
            by_card[usize::from(combo.low().id())] += w;
        }
        // Inclusion-exclusion: the identical combo was subtracted twice.
        self.ranges[0]
            .combos()
            .map(|(combo, w)| {
                let blocked = by_card[usize::from(combo.high().id())]
                    + by_card[usize::from(combo.low().id())]
                    - ip.weight(combo);
                w * (total - blocked)
            })
            .sum()
    }
}

/// The better hand on a five-card board, `None` for a tie. The hole cards must not overlap the
/// board or each other.
pub fn showdown_winner(oop: Combo, ip: Combo, board: &[Card]) -> Result<Option<Side>> {
    if board.len() != 5 {
        return Err(EngineError::invalid_request(
            "a showdown needs five board cards",
        ));
    }
    if oop.cards().intersects(ip.cards()) {
        return Err(EngineError::invalid_request("the two hands share a card"));
    }
    let a = evaluate_with_board(oop, board)?;
    let b = evaluate_with_board(ip, board)?;
    Ok(match a.cmp(&b) {
        Ordering::Greater => Some(Side::Oop),
        Ordering::Less => Some(Side::Ip),
        Ordering::Equal => None,
    })
}
