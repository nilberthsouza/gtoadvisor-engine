use crate::{Card, CardSet, HandClass, NUM_COMBOS};
use engine_core::EngineError;
use std::fmt;
use std::str::FromStr;

/// Two distinct hole cards, stored high id first so each pair has exactly one form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    hi: Card,
    lo: Card,
}

impl Combo {
    /// Build from two cards in any order; they must differ.
    pub fn new(a: Card, b: Card) -> Result<Combo, EngineError> {
        match a.id().cmp(&b.id()) {
            std::cmp::Ordering::Equal => Err(EngineError::invalid_request(format!(
                "combo needs two different cards, got {a} twice"
            ))),
            std::cmp::Ordering::Greater => Ok(Combo { hi: a, lo: b }),
            std::cmp::Ordering::Less => Ok(Combo { hi: b, lo: a }),
        }
    }

    /// Higher-id card.
    pub const fn high(self) -> Card {
        self.hi
    }

    /// Lower-id card.
    pub const fn low(self) -> Card {
        self.lo
    }

    /// Index `0..1326`.
    pub fn index(self) -> usize {
        let hi = self.hi.id() as usize;
        hi * (hi - 1) / 2 + self.lo.id() as usize
    }

    /// Combo for an index, or `None` when `index >= 1326`.
    pub fn from_index(index: usize) -> Option<Combo> {
        if index >= NUM_COMBOS {
            return None;
        }
        let mut hi = ((1.0 + (1.0 + 8.0 * index as f64).sqrt()) / 2.0) as usize;
        while hi * (hi - 1) / 2 > index {
            hi -= 1;
        }
        while (hi + 1) * hi / 2 <= index {
            hi += 1;
        }
        let lo = index - hi * (hi - 1) / 2;
        Some(Combo {
            hi: Card::from_id(hi as u8)?,
            lo: Card::from_id(lo as u8)?,
        })
    }

    /// All 1326 combos in index order.
    pub fn all() -> impl Iterator<Item = Combo> {
        (0..NUM_COMBOS).filter_map(Combo::from_index)
    }

    /// The two cards as a set.
    pub fn cards(self) -> CardSet {
        let mut s = CardSet::EMPTY;
        s.insert(self.hi);
        s.insert(self.lo);
        s
    }

    /// True when the combo uses any card of `dead`.
    pub fn conflicts_with(self, dead: CardSet) -> bool {
        dead.contains(self.hi) || dead.contains(self.lo)
    }

    /// Hand class (`AKs`, `QQ`, ...).
    pub fn class(self) -> HandClass {
        HandClass::of(self)
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Higher rank first; ties broken by suit order, so the text is canonical.
        let (a, b) = if (self.hi.rank(), self.hi.suit()) >= (self.lo.rank(), self.lo.suit()) {
            (self.hi, self.lo)
        } else {
            (self.lo, self.hi)
        };
        write!(f, "{a}{b}")
    }
}

impl FromStr for Combo {
    type Err = EngineError;

    fn from_str(s: &str) -> Result<Combo, EngineError> {
        if s.len() != 4 || !s.is_ascii() {
            return Err(EngineError::invalid_request(format!("invalid combo {s:?}")));
        }
        Combo::new(s[0..2].parse()?, s[2..4].parse()?)
    }
}

crate::serde_as_str!(Combo);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_are_1326_unique_indices_covering_the_range() {
        let mut seen = HashSet::new();
        for (i, c) in Combo::all().enumerate() {
            assert_eq!(c.index(), i);
            assert!(seen.insert(c));
        }
        assert_eq!(seen.len(), 1326);
        assert!(Combo::from_index(1326).is_none());
    }

    #[test]
    fn index_round_trips_for_every_pair_of_cards() {
        for a in Card::all() {
            for b in Card::all().filter(|&b| b != a) {
                let c = Combo::new(a, b).unwrap();
                assert_eq!(Combo::from_index(c.index()), Some(c));
                assert_eq!(c, Combo::new(b, a).unwrap());
            }
        }
    }

    #[test]
    fn rejects_identical_cards() {
        let a: Card = "As".parse().unwrap();
        assert!(Combo::new(a, a).is_err());
    }

    #[test]
    fn text_round_trip_and_canonical_form() {
        for c in Combo::all() {
            let text = c.to_string();
            assert_eq!(text.parse::<Combo>().unwrap(), c, "{text}");
        }
        assert_eq!("KdAs".parse::<Combo>().unwrap().to_string(), "AsKd");
        assert!("AsAs".parse::<Combo>().is_err());
        assert!("As".parse::<Combo>().is_err());
        assert!("AsKdQh".parse::<Combo>().is_err());
    }

    #[test]
    fn conflicts_with_dead_cards() {
        let c: Combo = "AsKd".parse().unwrap();
        let dead = CardSet::from_cards(&["Kd".parse().unwrap()]).unwrap();
        assert!(c.conflicts_with(dead));
        assert!(!c.conflicts_with(CardSet::EMPTY));
        assert_eq!(c.cards().len(), 2);
    }
}
