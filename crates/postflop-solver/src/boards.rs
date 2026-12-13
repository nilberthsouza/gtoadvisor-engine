//! The tree of run-outs, independent of the betting.

use cards::{Card, Combo};
use engine_core::{EngineError, Result};
use game_tree::{rename, Coverage, Isomorphism};
use hand_evaluator::evaluate_with_board;
use std::collections::HashMap;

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
    /// River only: per player, `(strength, hand)` from weakest to strongest.
    pub order: [Vec<(u32, usize)>; 2],
}

pub(crate) struct Boards {
    pub list: Vec<Board>,
    /// Per block, the number of boards after 0, 1 and 2 cards beyond the starting one.
    pub per_block: Vec<[usize; 3]>,
}

struct Builder<'a> {
    iso: &'a Isomorphism,
    hands: &'a [Vec<Combo>; 2],
    index: [HashMap<Combo, usize>; 2],
    boards: Boards,
}

impl Builder<'_> {
    fn add(&mut self, cards: Vec<Card>, depth: usize, block: usize) -> Result<usize> {
        let id = self.boards.list.len();
        if block == self.boards.per_block.len() {
            self.boards.per_block.push([0; 3]);
        }
        let slot = self.boards.per_block[block][depth];
        self.boards.per_block[block][depth] += 1;
        self.boards.list.push(Board {
            cards: cards.clone(),
            block,
            slot,
            branches: Vec::new(),
            order: [Vec::new(), Vec::new()],
        });
        if cards.len() == 5 {
            for p in 0..2 {
                let mut order = Vec::with_capacity(self.hands[p].len());
                for (h, &combo) in self.hands[p].iter().enumerate() {
                    // A hand using a board card never plays here; its strength is irrelevant.
                    let strength = if cards.iter().any(|&c| combo.cards().contains(c)) {
                        0
                    } else {
                        evaluate_with_board(combo, &cards)?.value()
                    };
                    order.push((strength, h));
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
            let below = if depth == 0 {
                self.boards.per_block.len()
            } else {
                block
            };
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
                per_block: Vec::new(),
            },
        };
        builder.add(start.to_vec(), 0, 0)?;
        Ok(builder.boards)
    }
}
