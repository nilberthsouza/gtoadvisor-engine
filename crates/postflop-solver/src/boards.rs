//! The tree of run-outs, independent of the betting.

use cards::{Card, Combo};
use engine_core::{EngineError, Result};
use game_tree::{rename, Coverage, Isomorphism};
use hand_evaluator::evaluate_with_board;
use std::collections::HashMap;

/// A hand that does not fit a board and so has no stored values there.
pub(crate) const NO_UNIT: u32 = u32::MAX;

/// Sizes of one storage block, per depth below the starting board.
#[derive(Default)]
pub(crate) struct Sizes {
    /// Number of boards.
    pub boards: usize,
    /// Units of each player, summed over those boards.
    pub units: [usize; 2],
}

/// Per depth sizes of one storage block.
pub(crate) struct BlockSizes {
    pub boards: [usize; 3],
    pub units: [[usize; 2]; 3],
}

/// One card of an equivalence group.
pub(crate) struct Member {
    pub card: Card,
    /// Suit renaming taking the representative card to this one.
    pub permutation: [u8; 4],
    /// For each player, `map[h]` is the hand that plays on the representative board as hand `h`
    /// plays on this one.
    pub map: [Vec<usize>; 2],
}

/// A dealt card: the board it leads to and the cards it stands for.
pub(crate) struct Branch {
    pub card: Card,
    pub board: usize,
    pub members: Vec<Member>,
}

pub(crate) struct Board {
    pub cards: Vec<Card>,
    /// Storage block: 0 for the starting board, then one per first card dealt, so everything
    /// below one turn card (starting on the flop) can be kept, and later moved, together.
    pub block: usize,
    /// Position among the boards of the same length in the same block.
    pub slot: usize,
    pub branches: Vec<Branch>,
    /// River only: per player, `(strength, hand)` from weakest to strongest, hands that fit
    /// the board only.
    pub order: [Vec<(u32, usize)>; 2],
    /// Per player and hand, the information unit whose strategy it plays, or [`NO_UNIT`].
    pub units: [Vec<u32>; 2],
    /// Per player, the number of units.
    pub count: [usize; 2],
    /// Per player, the units of the earlier boards of the same block and depth.
    pub start: [usize; 2],
    /// Per player, whether several hands share a unit (a card abstraction).
    pub shared: [bool; 2],
}

pub(crate) struct Boards {
    pub list: Vec<Board>,
    /// Sizes of each storage block, filled by [`Boards::lay_out`].
    pub blocks: Vec<BlockSizes>,
    /// Cards on the starting board.
    start: usize,
}

struct Builder<'a> {
    iso: &'a Isomorphism,
    hands: &'a [Vec<Combo>; 2],
    index: [HashMap<Combo, usize>; 2],
    boards: Boards,
    /// Per block, the boards seen so far at each depth.
    slots: Vec<[usize; 3]>,
}

impl Builder<'_> {
    fn add(&mut self, cards: Vec<Card>, depth: usize, block: usize) -> Result<usize> {
        let id = self.boards.list.len();
        if block == self.slots.len() {
            self.slots.push([0; 3]);
        }
        let slot = self.slots[block][depth];
        self.slots[block][depth] += 1;
        let fits = |hand: &Combo| !cards.iter().any(|&c| hand.cards().contains(c));
        let mut units: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
        let mut count = [0; 2];
        for p in 0..2 {
            for hand in &self.hands[p] {
                if fits(hand) {
                    units[p].push(count[p] as u32);
                    count[p] += 1;
                } else {
                    units[p].push(NO_UNIT);
                }
            }
        }
        self.boards.list.push(Board {
            cards: cards.clone(),
            block,
            slot,
            branches: Vec::new(),
            order: [Vec::new(), Vec::new()],
            units,
            count,
            start: [0; 2],
            shared: [false; 2],
        });
        if cards.len() == 5 {
            for p in 0..2 {
                let mut order = Vec::with_capacity(self.hands[p].len());
                for (h, &combo) in self.hands[p].iter().enumerate() {
                    if self.boards.list[id].units[p][h] != NO_UNIT {
                        order.push((evaluate_with_board(combo, &cards)?.value(), h));
                    }
                }
                order.sort_unstable();
                self.boards.list[id].order[p] = order;
            }
            return Ok(id);
        }
        let mut branches = Vec::new();
        for deal in self.iso.deals(&cards, Coverage::Full)?.deals {
            let mut members = Vec::new();
            for (card, permutation) in self.iso.members(&cards, deal.card)? {
                members.push(self.member(card, permutation)?);
            }
            let mut longer = cards.clone();
            longer.push(deal.card);
            let below = if depth == 0 { self.slots.len() } else { block };
            let board = self.add(longer, depth + 1, below)?;
            branches.push(Branch {
                card: deal.card,
                board,
                members,
            });
        }
        self.boards.list[id].branches = branches;
        Ok(id)
    }

    fn member(&self, card: Card, permutation: [u8; 4]) -> Result<Member> {
        let mut inverse = [0u8; 4];
        for (from, &to) in permutation.iter().enumerate() {
            inverse[usize::from(to)] = from as u8;
        }
        let mut map: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
        for (p, out) in map.iter_mut().enumerate() {
            for &hand in &self.hands[p] {
                let other = Combo::new(rename(hand.high(), inverse), rename(hand.low(), inverse))?;
                out.push(*self.index[p].get(&other).ok_or_else(|| {
                    EngineError::internal("range is not symmetric under its isomorphism")
                })?);
            }
        }
        Ok(Member {
            card,
            permutation,
            map,
        })
    }
}

impl Boards {
    /// Replace the units of one board and player by at most `limit` buckets of similar equity.
    pub(crate) fn bucket(&mut self, board: usize, player: usize, equity: &[f64], limit: usize) {
        let here = &mut self.list[board];
        // Rounded so that hands that differ only by a suit renaming compare equal.
        let key = |h: usize| (equity[h] * 1e9).round() as i64;
        let mut live: Vec<usize> = (0..equity.len())
            .filter(|&h| here.units[player][h] != NO_UNIT)
            .collect();
        live.sort_by_key(|&h| (key(h), h));
        let (mut bucket, mut count, mut tie) = (0, 0u32, None);
        let mut last = usize::MAX;
        for (position, &h) in live.iter().enumerate() {
            if tie != Some(key(h)) {
                tie = Some(key(h));
                bucket = position * limit.min(live.len()) / live.len();
            }
            if bucket != last {
                last = bucket;
                count += 1;
            }
            here.units[player][h] = count - 1;
        }
        here.shared[player] = (count as usize) < live.len();
        here.count[player] = count as usize;
    }

    /// Give every board its place in the storage of its block.
    pub(crate) fn lay_out(&mut self) {
        let mut sizes: Vec<[Sizes; 3]> = Vec::new();
        for board in &mut self.list {
            while sizes.len() <= board.block {
                sizes.push(Default::default());
            }
            let at = &mut sizes[board.block][board.cards.len() - self.start];
            board.start = at.units;
            at.boards += 1;
            at.units[0] += board.count[0];
            at.units[1] += board.count[1];
        }
        self.blocks = sizes
            .into_iter()
            .map(|depths| BlockSizes {
                boards: [depths[0].boards, depths[1].boards, depths[2].boards],
                units: [depths[0].units, depths[1].units, depths[2].units],
            })
            .collect();
    }

    pub(crate) fn build(
        start: &[Card],
        iso: &Isomorphism,
        hands: &[Vec<Combo>; 2],
    ) -> Result<Boards> {
        let index =
            [0, 1].map(|p: usize| hands[p].iter().enumerate().map(|(i, &c)| (c, i)).collect());
        let mut builder = Builder {
            iso,
            hands,
            index,
            boards: Boards {
                list: Vec::new(),
                blocks: Vec::new(),
                start: start.len(),
            },
            slots: Vec::new(),
        };
        builder.add(start.to_vec(), 0, 0)?;
        Ok(builder.boards)
    }
}
