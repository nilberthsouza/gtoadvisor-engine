//! Board texture, used as metadata when solving many boards.

use crate::{Card, CardSet, Suit};
use engine_core::{EngineError, Result};

/// How the suits of the flop are spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SuitTexture {
    /// Three different suits.
    Rainbow,
    /// Two cards of one suit.
    TwoTone,
    /// Three cards of one suit.
    Monotone,
}

/// Texture of a board of three to five cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Texture {
    /// Suits of the first three cards.
    pub suits: SuitTexture,
    /// Some rank appears more than once on the whole board.
    pub paired: bool,
}

/// Classify `board` (three to five different cards, flop first).
pub fn texture(board: &[Card]) -> Result<Texture> {
    if !(3..=5).contains(&board.len()) {
        return Err(EngineError::invalid_request(format!(
            "a board has 3 to 5 cards, got {}",
            board.len()
        )));
    }
    CardSet::from_cards(board)?;
    let most = Suit::ALL
        .iter()
        .map(|&s| board[..3].iter().filter(|c| c.suit() == s).count())
        .max()
        .unwrap_or(0);
    let suits = match most {
        1 => SuitTexture::Rainbow,
        2 => SuitTexture::TwoTone,
        _ => SuitTexture::Monotone,
    };
    let paired = board
        .iter()
        .enumerate()
        .any(|(i, c)| board[..i].iter().any(|d| d.rank() == c.rank()));
    Ok(Texture { suits, paired })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(text: &str) -> Vec<Card> {
        text.split(' ').map(|c| c.parse().unwrap()).collect()
    }

    #[test]
    fn classifies_flop_suits_and_pairs() {
        let t = |text| texture(&board(text)).unwrap();
        assert_eq!(t("As 7d 2c").suits, SuitTexture::Rainbow);
        assert_eq!(t("As 7s 2c").suits, SuitTexture::TwoTone);
        assert_eq!(t("As 7s 2s").suits, SuitTexture::Monotone);
        assert!(!t("As 7d 2c").paired);
        assert!(t("As Ad 2c").paired);
        assert!(t("As 7d 2c 7h").paired);
        // Later cards do not change the flop's suit texture.
        assert_eq!(t("As 7d 2c Ks Qs").suits, SuitTexture::Rainbow);
    }

    #[test]
    fn refuses_bad_boards() {
        assert!(texture(&board("As 7d")).is_err());
        assert!(texture(&board("As As 2c")).is_err());
    }
}
