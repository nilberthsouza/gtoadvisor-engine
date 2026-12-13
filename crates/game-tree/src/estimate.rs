//! How big a spot is before solving it.
//!
//! Upper bound: every combo of a range is counted on every run-out, although some are blocked by
//! the cards dealt. Memory counts the solver's two `f32` (regret and strategy sum) per action, per
//! combo, per run-out; the betting tree itself is negligible next to it.

use crate::{Coverage, Isomorphism, PostflopNode, PostflopTree, Side, SpotRanges};
use cards::Card;
use engine_core::{EngineError, ErrorCode, Result};

const BYTES_PER_ACTION: u64 = 8;

/// Size of a spot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Estimate {
    /// Nodes of the betting tree.
    pub nodes: u64,
    /// Decision nodes of the betting tree.
    pub decision_nodes: u64,
    /// Boards to solve on the starting street and on each later one, equivalent ones collapsed.
    pub boards: Vec<u64>,
    /// The same without collapsing.
    pub boards_without_isomorphism: Vec<u64>,
    /// Information sets: decision, combo and board.
    pub information_sets: u64,
    /// Bytes for regrets and strategy sums.
    pub bytes: u64,
    /// The same without collapsing equivalent cards.
    pub bytes_without_isomorphism: u64,
}

impl Estimate {
    /// Refuse a spot that does not fit in `budget` bytes.
    pub fn check_budget(&self, budget: u64) -> Result<()> {
        if self.bytes > budget {
            return Err(EngineError::new(
                ErrorCode::InsufficientMemory,
                format!(
                    "solving needs about {} MB and the budget is {} MB; reduce sizes, raises or \
                     ranges",
                    self.bytes.div_ceil(1 << 20),
                    budget >> 20
                ),
            ));
        }
        Ok(())
    }
}

/// Estimate a tree with the ranges it will be solved with, assuming every card is covered.
pub fn estimate(tree: &PostflopTree, ranges: &SpotRanges) -> Result<Estimate> {
    let board = tree.board();
    let iso = Isomorphism::new(ranges.range(Side::Oop), ranges.range(Side::Ip));

    let mut boards = vec![1u64];
    let mut raw = vec![1u64];
    let mut current: Vec<Vec<Card>> = vec![board.to_vec()];
    for length in board.len()..5 {
        let mut next = Vec::new();
        for b in &current {
            for deal in iso.deals(b, Coverage::Full)?.deals {
                let mut longer = b.clone();
                longer.push(deal.card);
                next.push(longer);
            }
        }
        boards.push(next.len() as u64);
        let last = raw.last().copied().unwrap_or(1);
        raw.push(last * (52 - length as u64));
        current = next;
    }

    let hands = [Side::Oop, Side::Ip].map(|s| ranges.range(s).combo_count() as u64);
    let (mut decisions, mut sets, mut actions, mut raw_actions) = (0u64, 0u64, 0u64, 0u64);
    for id in 0..tree.len() {
        let Some(PostflopNode::Decision(d)) = tree.node(id) else {
            continue;
        };
        let k = d.street.board_len() - board.len();
        let held = hands[d.player.index()];
        let offered = d.edges.len() as u64;
        decisions += 1;
        sets = sets.saturating_add(held * boards[k]);
        actions = actions.saturating_add(offered * held * boards[k]);
        raw_actions = raw_actions.saturating_add(offered * held * raw[k]);
    }
    Ok(Estimate {
        nodes: tree.len() as u64,
        decision_nodes: decisions,
        boards,
        boards_without_isomorphism: raw,
        information_sets: sets,
        bytes: actions.saturating_mul(BYTES_PER_ACTION),
        bytes_without_isomorphism: raw_actions.saturating_mul(BYTES_PER_ACTION),
    })
}
