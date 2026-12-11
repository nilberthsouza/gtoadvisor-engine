use engine_core::EngineError;
use std::fmt;
use std::str::FromStr;

const RANK_CHARS: [char; 13] = [
    '2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A',
];
const SUIT_CHARS: [char; 4] = ['c', 'd', 'h', 's'];

/// Card rank, `2` (0) to `A` (12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rank(u8);

impl Rank {
    /// Deuce.
    pub const TWO: Rank = Rank(0);
    /// Ace.
    pub const ACE: Rank = Rank(12);
    /// All ranks, ascending.
    pub const ALL: [Rank; 13] = [
        Rank(0),
        Rank(1),
        Rank(2),
        Rank(3),
        Rank(4),
        Rank(5),
        Rank(6),
        Rank(7),
        Rank(8),
        Rank(9),
        Rank(10),
        Rank(11),
        Rank(12),
    ];

    /// Rank from `0..13`.
    pub const fn from_value(v: u8) -> Option<Rank> {
        if v < 13 {
            Some(Rank(v))
        } else {
            None
        }
    }

    /// Value `0..13`.
    pub const fn value(self) -> u8 {
        self.0
    }

    /// Character `2..9 T J Q K A`.
    pub const fn to_char(self) -> char {
        RANK_CHARS[self.0 as usize]
    }

    /// Parse a rank character (upper case; `t` is not accepted).
    pub fn from_char(c: char) -> Option<Rank> {
        RANK_CHARS
            .iter()
            .position(|&x| x == c)
            .map(|i| Rank(i as u8))
    }
}

impl fmt::Display for Rank {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_char())
    }
}

/// Card suit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Suit {
    /// Clubs, `c`.
    Clubs = 0,
    /// Diamonds, `d`.
    Diamonds = 1,
    /// Hearts, `h`.
    Hearts = 2,
    /// Spades, `s`.
    Spades = 3,
}

impl Suit {
    /// All suits in numbering order.
    pub const ALL: [Suit; 4] = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];

    /// Suit from `0..4`.
    pub const fn from_value(v: u8) -> Option<Suit> {
        match v {
            0 => Some(Suit::Clubs),
            1 => Some(Suit::Diamonds),
            2 => Some(Suit::Hearts),
            3 => Some(Suit::Spades),
            _ => None,
        }
    }

    /// Value `0..4`.
    pub const fn value(self) -> u8 {
        self as u8
    }

    /// Character `c d h s`.
    pub const fn to_char(self) -> char {
        SUIT_CHARS[self as usize]
    }

    /// Parse a suit character (lower case).
    pub fn from_char(c: char) -> Option<Suit> {
        SUIT_CHARS
            .iter()
            .position(|&x| x == c)
            .and_then(|i| Suit::from_value(i as u8))
    }
}

impl fmt::Display for Suit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_char())
    }
}

/// One of the 52 cards. Ordered by id (rank first, then suit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Card(u8);

impl Card {
    /// Build from rank and suit.
    pub const fn new(rank: Rank, suit: Suit) -> Card {
        Card(rank.0 * 4 + suit as u8)
    }

    /// Card from its id `0..52`.
    pub const fn from_id(id: u8) -> Option<Card> {
        if id < 52 {
            Some(Card(id))
        } else {
            None
        }
    }

    /// Id `0..52`.
    pub const fn id(self) -> u8 {
        self.0
    }

    /// Rank.
    pub const fn rank(self) -> Rank {
        Rank(self.0 / 4)
    }

    /// Suit.
    pub const fn suit(self) -> Suit {
        match self.0 % 4 {
            0 => Suit::Clubs,
            1 => Suit::Diamonds,
            2 => Suit::Hearts,
            _ => Suit::Spades,
        }
    }

    /// All 52 cards in id order.
    pub fn all() -> impl Iterator<Item = Card> {
        (0..52u8).map(Card)
    }
}

impl fmt::Display for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.rank(), self.suit())
    }
}

impl FromStr for Card {
    type Err = EngineError;

    fn from_str(s: &str) -> Result<Card, EngineError> {
        let mut it = s.chars();
        let (r, su, rest) = (it.next(), it.next(), it.next());
        match (
            r.and_then(Rank::from_char),
            su.and_then(Suit::from_char),
            rest,
        ) {
            (Some(rank), Some(suit), None) => Ok(Card::new(rank, suit)),
            _ => Err(EngineError::invalid_request(format!("invalid card {s:?}"))),
        }
    }
}

crate::serde_as_str!(Card);
crate::serde_as_str!(Rank);
crate::serde_as_str!(Suit);

impl FromStr for Rank {
    type Err = EngineError;
    fn from_str(s: &str) -> Result<Rank, EngineError> {
        let mut it = s.chars();
        match (it.next().and_then(Rank::from_char), it.next()) {
            (Some(r), None) => Ok(r),
            _ => Err(EngineError::invalid_request(format!("invalid rank {s:?}"))),
        }
    }
}

impl FromStr for Suit {
    type Err = EngineError;
    fn from_str(s: &str) -> Result<Suit, EngineError> {
        let mut it = s.chars();
        match (it.next().and_then(Suit::from_char), it.next()) {
            (Some(x), None) => Ok(x),
            _ => Err(EngineError::invalid_request(format!("invalid suit {s:?}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_cover_0_to_51_and_round_trip() {
        let mut seen = [false; 52];
        for r in Rank::ALL {
            for s in Suit::ALL {
                let c = Card::new(r, s);
                assert!(c.id() < 52);
                assert!(!seen[c.id() as usize], "duplicate id");
                seen[c.id() as usize] = true;
                assert_eq!((c.rank(), c.suit()), (r, s));
                assert_eq!(Card::from_id(c.id()), Some(c));
            }
        }
        assert!(seen.iter().all(|&x| x));
        assert_eq!(Card::from_id(52), None);
    }

    #[test]
    fn text_round_trip_for_every_card() {
        for c in Card::all() {
            let text = c.to_string();
            assert_eq!(text.len(), 2);
            assert_eq!(text.parse::<Card>().unwrap(), c);
        }
        assert_eq!("As".parse::<Card>().unwrap().rank(), Rank::ACE);
        assert_eq!("2c".parse::<Card>().unwrap().id(), 0);
    }

    #[test]
    fn rejects_bad_text() {
        for bad in ["", "A", "Asx", "as", "AS", "1s", "Ax", "10s", " As", "Ａs"] {
            assert!(bad.parse::<Card>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn rank_order_follows_poker_strength() {
        assert!(Rank::from_char('A').unwrap() > Rank::from_char('K').unwrap());
        assert!(Rank::from_char('T').unwrap() > Rank::from_char('9').unwrap());
        assert_eq!(Rank::TWO.value(), 0);
        assert_eq!(Rank::from_value(13), None);
    }

    #[test]
    fn serde_uses_strings() {
        let c: Card = "Td".parse().unwrap();
        assert_eq!(serde_json::to_string(&c).unwrap(), "\"Td\"");
        assert_eq!(serde_json::from_str::<Card>("\"Td\"").unwrap(), c);
        assert!(serde_json::from_str::<Card>("\"Zz\"").is_err());
    }
}
