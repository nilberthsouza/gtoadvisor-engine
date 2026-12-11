use crate::Card;
use engine_core::{EngineError, Result};

/// A set of cards as a 52-bit mask. Cheap to copy; used for dead cards and board removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CardSet(u64);

impl CardSet {
    /// The empty set.
    pub const EMPTY: CardSet = CardSet(0);

    /// Build from cards, rejecting duplicates.
    pub fn from_cards(cards: &[Card]) -> Result<CardSet> {
        let mut set = CardSet::EMPTY;
        for &c in cards {
            if !set.insert(c) {
                return Err(EngineError::invalid_request(format!("duplicate card {c}")));
            }
        }
        Ok(set)
    }

    /// Raw mask (bit `id` set for each member).
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Add a card; returns `false` if it was already present.
    pub fn insert(&mut self, card: Card) -> bool {
        let bit = 1u64 << card.id();
        let new = self.0 & bit == 0;
        self.0 |= bit;
        new
    }

    /// Remove a card; returns `true` if it was present.
    pub fn remove(&mut self, card: Card) -> bool {
        let bit = 1u64 << card.id();
        let had = self.0 & bit != 0;
        self.0 &= !bit;
        had
    }

    /// Membership.
    pub const fn contains(self, card: Card) -> bool {
        self.0 & (1u64 << card.id()) != 0
    }

    /// Number of cards.
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// True when empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Union.
    pub const fn union(self, other: CardSet) -> CardSet {
        CardSet(self.0 | other.0)
    }

    /// True when the sets share a card.
    pub const fn intersects(self, other: CardSet) -> bool {
        self.0 & other.0 != 0
    }

    /// Members in ascending id order.
    pub fn cards(self) -> Vec<Card> {
        Card::all().filter(|&c| self.contains(c)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Card {
        s.parse().unwrap()
    }

    #[test]
    fn insert_contains_remove() {
        let mut s = CardSet::EMPTY;
        assert!(s.is_empty());
        assert!(s.insert(c("As")));
        assert!(!s.insert(c("As")));
        assert!(s.contains(c("As")));
        assert!(!s.contains(c("Ah")));
        assert_eq!(s.len(), 1);
        assert!(s.remove(c("As")));
        assert!(!s.remove(c("As")));
        assert!(s.is_empty());
    }

    #[test]
    fn from_cards_rejects_duplicates() {
        assert!(CardSet::from_cards(&[c("As"), c("Kd")]).is_ok());
        assert!(CardSet::from_cards(&[c("As"), c("Kd"), c("As")]).is_err());
    }

    #[test]
    fn full_deck_has_52_and_round_trips() {
        let all: Vec<Card> = Card::all().collect();
        let s = CardSet::from_cards(&all).unwrap();
        assert_eq!(s.len(), 52);
        assert_eq!(s.cards(), all);
    }

    #[test]
    fn union_and_intersects() {
        let a = CardSet::from_cards(&[c("As"), c("Kd")]).unwrap();
        let b = CardSet::from_cards(&[c("Kd"), c("2c")]).unwrap();
        let d = CardSet::from_cards(&[c("3c")]).unwrap();
        assert!(a.intersects(b));
        assert!(!a.intersects(d));
        assert_eq!(a.union(b).len(), 3);
    }
}
