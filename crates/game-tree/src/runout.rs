//! Which turn and river cards need to be looked at.
//!
//! Two cards are equivalent when a renaming of suits turns one into the other while leaving the
//! flop (as a set), every later board card and both ranges unchanged. One card then stands for
//! the whole group, with the group size as its weight.

use cards::{Card, CardSet, Combo, Suit};
use engine_core::{rng::EngineRng, EngineError, Result};
use ranges::Range;

/// One card to deal and how many cards it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deal {
    /// The representative card (the lowest of its group).
    pub card: Card,
    /// Cards it stands for.
    pub weight: u32,
}

/// Which cards a result covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// Every card, equivalent ones collapsed.
    Full,
    /// A random subset of the cards, drawn without replacement.
    Sampled {
        /// Cards drawn per street.
        cards: usize,
        /// Seed of the draw.
        seed: u64,
    },
}

/// The cards of one chance node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deals {
    /// Cards to deal, by ascending card id.
    pub deals: Vec<Deal>,
    /// Cards that could come.
    pub total: u32,
    /// Cards the deals stand for; less than `total` only when sampled.
    pub covered: u32,
}

/// The suit renamings that leave both ranges unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Isomorphism {
    permutations: Vec<[u8; 4]>,
}

/// `card` with its suit renamed.
pub fn rename(card: Card, permutation: [u8; 4]) -> Card {
    let suit = Suit::from_value(permutation[usize::from(card.suit().value())]);
    Card::new(card.rank(), suit.unwrap_or(card.suit()))
}

fn all_permutations() -> Vec<[u8; 4]> {
    let mut out = Vec::with_capacity(24);
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                if a != b && a != c && b != c {
                    out.push([a, b, c, 6 - a - b - c]);
                }
            }
        }
    }
    out
}

fn keeps_range(range: &Range, permutation: [u8; 4]) -> bool {
    Combo::all().all(|combo| {
        let renamed = Combo::new(
            rename(combo.high(), permutation),
            rename(combo.low(), permutation),
        );
        renamed.is_ok_and(|r| (range.weight(r) - range.weight(combo)).abs() <= 1e-12)
    })
}

impl Isomorphism {
    /// The renamings valid for these two ranges.
    pub fn new(oop: &Range, ip: &Range) -> Isomorphism {
        let permutations = all_permutations()
            .into_iter()
            .filter(|&p| keeps_range(oop, p) && keeps_range(ip, p))
            .collect();
        Isomorphism { permutations }
    }

    fn keeping_board(&self, board: &[Card]) -> Result<Vec<[u8; 4]>> {
        if !(3..=4).contains(&board.len()) {
            return Err(EngineError::invalid_request(format!(
                "a card is dealt after a board of 3 or 4 cards, got {}",
                board.len()
            )));
        }
        let flop = CardSet::from_cards(&board[..3])?;
        CardSet::from_cards(board)?;
        Ok(self
            .permutations
            .iter()
            .copied()
            .filter(|&p| {
                board[..3].iter().all(|&c| flop.contains(rename(c, p)))
                    && board[3..].iter().all(|&c| rename(c, p) == c)
            })
            .collect())
    }

    /// Every card that `card` stands for after `board`, each with a suit renaming (old suit to
    /// new, by suit value) that takes `card` to it.
    pub fn members(&self, board: &[Card], card: Card) -> Result<Vec<(Card, [u8; 4])>> {
        let mut out: Vec<(Card, [u8; 4])> = Vec::new();
        for p in self.keeping_board(board)? {
            let image = rename(card, p);
            if !out.iter().any(|m| m.0 == image) {
                out.push((image, p));
            }
        }
        Ok(out)
    }

    /// The cards to deal after `board`.
    pub fn deals(&self, board: &[Card], coverage: Coverage) -> Result<Deals> {
        let permutations = self.keeping_board(board)?;
        let mut left: Vec<Card> = Card::all().filter(|c| !board.contains(c)).collect();
        let total = left.len() as u32;
        let deals = match coverage {
            Coverage::Full => {
                let mut seen = CardSet::EMPTY;
                let mut deals = Vec::new();
                for &card in &left {
                    if seen.contains(card) {
                        continue;
                    }
                    // The identity is always present, so the card counts itself.
                    let mut weight = 0;
                    for &p in &permutations {
                        if seen.insert(rename(card, p)) {
                            weight += 1;
                        }
                    }
                    deals.push(Deal { card, weight });
                }
                deals
            }
            Coverage::Sampled { cards, seed } => {
                if cards == 0 || cards > left.len() {
                    return Err(EngineError::invalid_request(format!(
                        "sample between 1 and {} cards, got {cards}",
                        left.len()
                    )));
                }
                let mut rng = EngineRng::stream(seed, &format!("runout-{}", board.len()));
                rng.shuffle(&mut left);
                left.truncate(cards);
                left.sort_unstable();
                left.iter().map(|&card| Deal { card, weight: 1 }).collect()
            }
        };
        let covered = deals.iter().map(|d| d.weight).sum();
        Ok(Deals {
            deals,
            total,
            covered,
        })
    }
}
