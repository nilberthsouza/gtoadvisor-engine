//! Playing-card primitives.
//!
//! Numbering (stable, relied on by indexing code in other crates):
//! - rank: `0..13`, `2` is 0 and `A` is 12;
//! - suit: clubs 0, diamonds 1, hearts 2, spades 3;
//! - card id: `rank * 4 + suit`, `0..52`;
//! - combo index: for card ids `hi > lo`, `hi * (hi - 1) / 2 + lo`, `0..1326`;
//! - hand class index: pairs `0..13`, suited `13..91`, offsuit `91..169`.

mod board;
mod card;
mod class;
mod combo;
mod deck;
mod set;

pub use board::{texture, SuitTexture, Texture};
pub use card::{Card, Rank, Suit};
pub use class::{ClassKind, HandClass};
pub use combo::Combo;
pub use deck::Deck;
pub use set::CardSet;

/// Cards in a deck.
pub const NUM_CARDS: usize = 52;
/// Distinct two-card starting hands.
pub const NUM_COMBOS: usize = 1326;
/// Distinct starting-hand classes (13 pairs, 78 suited, 78 offsuit).
pub const NUM_CLASSES: usize = 169;

/// Serialise a type as its `Display` string and read it back with `FromStr`.
macro_rules! serde_as_str {
    ($t:ty) => {
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> serde::Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let text = <String as serde::Deserialize>::deserialize(d)?;
                text.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}
pub(crate) use serde_as_str;
