use engine_core::EngineError;
use std::fmt;
use std::str::FromStr;

/// Table positions for up to nine players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Position {
    /// Under the gun.
    Utg,
    /// UTG+1.
    Utg1,
    /// UTG+2.
    Utg2,
    /// Lojack.
    Lj,
    /// Hijack.
    Hj,
    /// Cutoff.
    Co,
    /// Button.
    Btn,
    /// Small blind.
    Sb,
    /// Big blind.
    Bb,
}

impl Position {
    const FULL_RING: [Position; 9] = [
        Position::Utg,
        Position::Utg1,
        Position::Utg2,
        Position::Lj,
        Position::Hj,
        Position::Co,
        Position::Btn,
        Position::Sb,
        Position::Bb,
    ];

    /// Contract name (`BTN`, `UTG+1`, ...).
    pub const fn as_str(self) -> &'static str {
        match self {
            Position::Utg => "UTG",
            Position::Utg1 => "UTG+1",
            Position::Utg2 => "UTG+2",
            Position::Lj => "LJ",
            Position::Hj => "HJ",
            Position::Co => "CO",
            Position::Btn => "BTN",
            Position::Sb => "SB",
            Position::Bb => "BB",
        }
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Position {
    type Err = EngineError;

    fn from_str(s: &str) -> Result<Position, EngineError> {
        Position::FULL_RING
            .iter()
            .copied()
            .find(|p| p.as_str() == s)
            .ok_or_else(|| EngineError::invalid_request(format!("unknown position {s:?}")))
    }
}

impl serde::Serialize for Position {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for Position {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Position, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(d)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Positions in preflop acting order for `n` players (2 to 9): first to act first, big blind
/// last. Heads-up the button posts the small blind and acts first preflop.
pub fn positions_for(n: usize) -> Option<Vec<Position>> {
    match n {
        2 => Some(vec![Position::Btn, Position::Bb]),
        3..=9 => Some(Position::FULL_RING[9 - n..].to_vec()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_for_every_table_size() {
        assert_eq!(positions_for(2).unwrap(), vec![Position::Btn, Position::Bb]);
        assert_eq!(
            positions_for(3).unwrap(),
            vec![Position::Btn, Position::Sb, Position::Bb]
        );
        assert_eq!(
            positions_for(6).unwrap(),
            vec![
                Position::Lj,
                Position::Hj,
                Position::Co,
                Position::Btn,
                Position::Sb,
                Position::Bb
            ]
        );
        assert_eq!(positions_for(9).unwrap().len(), 9);
        assert_eq!(positions_for(9).unwrap()[0], Position::Utg);
        assert!(positions_for(1).is_none());
        assert!(positions_for(10).is_none());
    }

    #[test]
    fn positions_are_unique_and_end_with_the_big_blind() {
        for n in 2..=9 {
            let p = positions_for(n).unwrap();
            assert_eq!(p.len(), n);
            assert_eq!(*p.last().unwrap(), Position::Bb);
            let mut sorted = p.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), n);
        }
    }

    #[test]
    fn names_round_trip() {
        for p in Position::FULL_RING {
            assert_eq!(p.to_string().parse::<Position>().unwrap(), p);
        }
        assert!("btn".parse::<Position>().is_err());
        assert!("".parse::<Position>().is_err());
    }
}
