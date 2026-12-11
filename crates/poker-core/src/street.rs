use serde::{Deserialize, Serialize};

/// Betting rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Street {
    /// Before the flop.
    Preflop,
    /// Three board cards.
    Flop,
    /// Four board cards.
    Turn,
    /// Five board cards.
    River,
}

impl Street {
    /// Board cards visible on this street.
    pub const fn board_len(self) -> usize {
        match self {
            Street::Preflop => 0,
            Street::Flop => 3,
            Street::Turn => 4,
            Street::River => 5,
        }
    }

    /// Cards dealt when this street begins.
    pub const fn cards_dealt(self) -> usize {
        match self {
            Street::Preflop => 0,
            Street::Flop => 3,
            Street::Turn | Street::River => 1,
        }
    }

    /// The following street, `None` after the river.
    pub const fn next(self) -> Option<Street> {
        match self {
            Street::Preflop => Some(Street::Flop),
            Street::Flop => Some(Street::Turn),
            Street::Turn => Some(Street::River),
            Street::River => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_sizes_and_order() {
        let order = [Street::Preflop, Street::Flop, Street::Turn, Street::River];
        let mut total = 0;
        for (i, s) in order.iter().enumerate() {
            total += s.cards_dealt();
            assert_eq!(s.board_len(), total);
            assert_eq!(s.next(), order.get(i + 1).copied());
        }
        assert_eq!(total, 5);
    }

    #[test]
    fn serialises_lowercase() {
        assert_eq!(serde_json::to_string(&Street::Flop).unwrap(), "\"flop\"");
    }
}
