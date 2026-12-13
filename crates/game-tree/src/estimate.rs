//! How big a spot is before solving it.
//!
//! Memory counts exactly what the solver allocates: regrets and strategy sums per action, hand and
//! run-out, only for hands that fit the board. The betting tree itself is negligible next to it.
//! With card buckets the figure is an upper bound, since hands of equal strength share one.

use crate::{Coverage, Isomorphism, PostflopNode, PostflopTree, Side, SpotRanges};
use cards::Card;
use engine_core::{EngineError, ErrorCode, Result};

/// How the values will be stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sizing {
    /// 16-bit values with a scale per board instead of `f32`.
    pub compact: bool,
    /// Most strategy buckets per street (flop, turn, river); `None` keeps every hand apart.
    pub buckets: [Option<usize>; 3],
}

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

/// Estimate a tree solved with `f32` storage and no abstraction.
pub fn estimate(tree: &PostflopTree, ranges: &SpotRanges) -> Result<Estimate> {
    estimate_with(tree, ranges, &Sizing::default())
}

/// Estimate a tree with the ranges and storage it will be solved with, assuming every card is
/// covered.
pub fn estimate_with(
    tree: &PostflopTree,
    ranges: &SpotRanges,
    sizing: &Sizing,
) -> Result<Estimate> {
    let board = tree.board();
    let iso = Isomorphism::new(ranges.range(Side::Oop), ranges.range(Side::Ip));
    let combos = [Side::Oop, Side::Ip].map(|s| ranges.reach(s));

    let mut boards = Vec::new();
    let mut raw = vec![1u64];
    // Per depth and player: units summed over the boards.
    let mut units: Vec<[u64; 2]> = Vec::new();
    let mut current: Vec<Vec<Card>> = vec![board.to_vec()];
    for length in board.len()..=5 {
        boards.push(current.len() as u64);
        let limit = sizing.buckets.get(length - 3).copied().flatten();
        let mut sum = [0u64; 2];
        for b in &current {
            for p in 0..2 {
                let live = combos[p]
                    .iter()
                    .filter(|(hand, _)| !b.iter().any(|&c| hand.cards().contains(c)))
                    .count();
                sum[p] += limit.map_or(live, |l| live.min(l)) as u64;
            }
        }
        units.push(sum);
        if length == 5 {
            break;
        }
        let mut next = Vec::new();
        for b in &current {
            for deal in iso.deals(b, Coverage::Full)?.deals {
                let mut longer = b.clone();
                longer.push(deal.card);
                next.push(longer);
            }
        }
        let last = raw.last().copied().unwrap_or(1);
        raw.push(last * (52 - length as u64));
        current = next;
    }

    let hands = [0, 1].map(|p| combos[p].len() as u64);
    // Two values (regret and strategy sum) per action and unit.
    let per_value = if sizing.compact { 4 } else { 8 };
    let (mut decisions, mut sets, mut bytes, mut raw_bytes) = (0u64, 0u64, 0u64, 0u64);
    for id in 0..tree.len() {
        let Some(PostflopNode::Decision(d)) = tree.node(id) else {
            continue;
        };
        let k = d.street.board_len() - board.len();
        let p = d.player.index();
        let offered = d.edges.len() as u64;
        decisions += 1;
        sets = sets.saturating_add(units[k][p]);
        bytes = bytes.saturating_add(offered * units[k][p] * per_value);
        if sizing.compact {
            // One f32 scale per board for each of the two stores.
            bytes = bytes.saturating_add(boards[k] * 8);
        }
        raw_bytes = raw_bytes.saturating_add(offered * hands[p] * raw[k] * per_value);
    }
    Ok(Estimate {
        nodes: tree.len() as u64,
        decision_nodes: decisions,
        boards,
        boards_without_isomorphism: raw,
        information_sets: sets,
        bytes,
        bytes_without_isomorphism: raw_bytes,
    })
}
