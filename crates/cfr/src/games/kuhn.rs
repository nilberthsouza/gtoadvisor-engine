//! Kuhn poker: three cards (0 = J, 1 = Q, 2 = K), one dealt to each player, ante 1, one bet of 1.
//!
//! Actions: `0` = pass (check or fold), `1` = bet (bet or call). History letters: `p` and `b`.
//! The first player's value at equilibrium is `-1/18`.

use crate::game::{Game, NodeKind};

const UNDEALT: u8 = u8::MAX;

/// Kuhn poker.
#[derive(Debug, Clone, Copy, Default)]
pub struct Kuhn;

/// A Kuhn state: the cards dealt so far and the betting history.
#[derive(Debug, Clone)]
pub struct KuhnState {
    cards: [u8; 2],
    history: String,
}

impl KuhnState {
    fn terminal(&self) -> bool {
        matches!(self.history.as_str(), "pp" | "bp" | "bb" | "pbp" | "pbb")
    }
}

impl Game for Kuhn {
    type State = KuhnState;

    fn root(&self) -> KuhnState {
        KuhnState {
            cards: [UNDEALT; 2],
            history: String::new(),
        }
    }

    fn kind(&self, state: &KuhnState) -> NodeKind {
        if state.cards.contains(&UNDEALT) {
            NodeKind::Chance
        } else if state.terminal() {
            NodeKind::Terminal
        } else {
            NodeKind::Player(state.history.len() % 2)
        }
    }

    fn utility(&self, state: &KuhnState, player: usize) -> f64 {
        let first = match state.history.as_str() {
            "bp" => 1.0,
            "pbp" => -1.0,
            other => {
                let stake = if other.contains('b') { 2.0 } else { 1.0 };
                if state.cards[0] > state.cards[1] {
                    stake
                } else {
                    -stake
                }
            }
        };
        if player == 0 {
            first
        } else {
            -first
        }
    }

    fn chance_outcomes(&self, state: &KuhnState) -> Vec<(KuhnState, f64)> {
        let (seat, taken) = if state.cards[0] == UNDEALT {
            (0, UNDEALT)
        } else {
            (1, state.cards[0])
        };
        let free: Vec<u8> = (0..3).filter(|c| *c != taken).collect();
        let p = 1.0 / free.len() as f64;
        free.into_iter()
            .map(|c| {
                let mut next = state.clone();
                next.cards[seat] = c;
                (next, p)
            })
            .collect()
    }

    fn num_actions(&self, _state: &KuhnState) -> usize {
        2
    }

    fn apply(&self, state: &KuhnState, action: usize) -> KuhnState {
        let mut next = state.clone();
        next.history.push(if action == 0 { 'p' } else { 'b' });
        next
    }

    fn info_set(&self, state: &KuhnState) -> String {
        let seat = state.history.len() % 2;
        format!("{}{}", state.cards[seat], state.history)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(actions: &[usize], cards: [u8; 2]) -> KuhnState {
        let mut s = Kuhn.root();
        s.cards = cards;
        for a in actions {
            s = Kuhn.apply(&s, *a);
        }
        s
    }

    #[test]
    fn payoffs_follow_the_rules() {
        // pass-pass: showdown for 1; bet-pass: first player wins the ante; bet-bet: showdown for 2.
        assert_eq!(Kuhn.utility(&play(&[0, 0], [2, 0]), 0), 1.0);
        assert_eq!(Kuhn.utility(&play(&[0, 0], [0, 2]), 0), -1.0);
        assert_eq!(Kuhn.utility(&play(&[1, 0], [0, 2]), 0), 1.0);
        assert_eq!(Kuhn.utility(&play(&[0, 1, 0], [2, 0]), 0), -1.0);
        assert_eq!(Kuhn.utility(&play(&[0, 1, 1], [2, 0]), 0), 2.0);
        assert_eq!(Kuhn.utility(&play(&[1, 1], [0, 2]), 1), 2.0);
    }

    #[test]
    fn kinds_follow_the_history() {
        assert_eq!(Kuhn.kind(&Kuhn.root()), NodeKind::Chance);
        assert_eq!(Kuhn.kind(&play(&[], [0, 1])), NodeKind::Player(0));
        assert_eq!(Kuhn.kind(&play(&[0], [0, 1])), NodeKind::Player(1));
        assert_eq!(Kuhn.kind(&play(&[0, 1], [0, 1])), NodeKind::Player(0));
        assert_eq!(Kuhn.kind(&play(&[0, 0], [0, 1])), NodeKind::Terminal);
    }

    #[test]
    fn deal_has_six_equally_likely_outcomes() {
        let mut total = 0.0;
        let mut count = 0;
        for (first, p) in Kuhn.chance_outcomes(&Kuhn.root()) {
            for (_, q) in Kuhn.chance_outcomes(&first) {
                total += p * q;
                count += 1;
            }
        }
        assert_eq!(count, 6);
        assert!((total - 1.0).abs() < 1e-12);
    }

    #[test]
    fn information_set_shows_only_the_own_card() {
        assert_eq!(Kuhn.info_set(&play(&[0, 1], [2, 0])), "2pb");
        assert_eq!(Kuhn.info_set(&play(&[0], [2, 0])), "0p");
    }
}
