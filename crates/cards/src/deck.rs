use crate::{Card, CardSet};
use engine_core::EngineRng;

/// A deck of cards dealt from the front. Dealing is deterministic given the RNG seed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deck {
    cards: Vec<Card>,
    next: usize,
}

impl Deck {
    /// A full 52-card deck in id order.
    pub fn new() -> Deck {
        Deck {
            cards: Card::all().collect(),
            next: 0,
        }
    }

    /// A deck without the given dead cards, in id order.
    pub fn without(dead: CardSet) -> Deck {
        Deck {
            cards: Card::all().filter(|&c| !dead.contains(c)).collect(),
            next: 0,
        }
    }

    /// Shuffle the undealt cards.
    pub fn shuffle(&mut self, rng: &mut EngineRng) {
        rng.shuffle(&mut self.cards[self.next..]);
    }

    /// Deal one card, or `None` when empty.
    pub fn deal(&mut self) -> Option<Card> {
        let card = self.cards.get(self.next).copied()?;
        self.next += 1;
        Some(card)
    }

    /// Undealt cards.
    pub fn remaining(&self) -> &[Card] {
        &self.cards[self.next..]
    }

    /// Number of undealt cards.
    pub fn len(&self) -> usize {
        self.cards.len() - self.next
    }

    /// True when no card is left.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for Deck {
    fn default() -> Deck {
        Deck::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_deck_deals_52_unique_cards() {
        let mut d = Deck::new();
        assert_eq!(d.len(), 52);
        let mut set = CardSet::EMPTY;
        while let Some(c) = d.deal() {
            assert!(set.insert(c));
        }
        assert_eq!(set.len(), 52);
        assert!(d.is_empty());
        assert_eq!(d.deal(), None);
    }

    #[test]
    fn without_removes_dead_cards() {
        let dead = CardSet::from_cards(&["As".parse().unwrap(), "Kd".parse().unwrap()]).unwrap();
        let d = Deck::without(dead);
        assert_eq!(d.len(), 50);
        assert!(d.remaining().iter().all(|&c| !dead.contains(c)));
    }

    #[test]
    fn shuffle_is_deterministic_and_a_permutation() {
        let mut a = Deck::new();
        let mut b = Deck::new();
        a.shuffle(&mut EngineRng::new(77));
        b.shuffle(&mut EngineRng::new(77));
        assert_eq!(a, b);
        assert_ne!(a, Deck::new());
        assert_eq!(CardSet::from_cards(a.remaining()).unwrap().len(), 52);
    }

    #[test]
    fn shuffle_only_touches_undealt_cards() {
        let mut d = Deck::new();
        let first = d.deal().unwrap();
        d.shuffle(&mut EngineRng::new(1));
        assert_eq!(d.len(), 51);
        assert!(!d.remaining().contains(&first));
    }
}
