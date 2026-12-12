//! Leduc poker: six cards (jack, queen, king, two suits each), ante 1, one private card each and
//! one public card after the first betting round. Bets are 2 in round one and 4 in round two,
//! with at most two raises per round. A pair with the public card beats any unpaired hand;
//! otherwise the higher rank wins and equal ranks split.
//!
//! Actions are listed per state: fold (only when facing a bet), call or check, raise (only below
//! the raise cap). Information sets use ranks only, as suits never change the value of a hand.

use crate::game::{Game, NodeKind};

const NONE: u8 = u8::MAX;
const MAX_RAISES: u8 = 2;
const DECK: u8 = 6;

/// Leduc poker.
#[derive(Debug, Clone, Copy, Default)]
pub struct Leduc;

/// A Leduc state.
#[derive(Debug, Clone)]
pub struct LeducState {
    hole: [u8; 2],
    board: u8,
    /// 0 and 1 are the two betting rounds, 2 means both are over.
    round: u8,
    to_act: usize,
    contrib: [u32; 2],
    raises: u8,
    acts: u8,
    folded: u8,
    history: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Fold,
    Call,
    Raise,
}

impl LeducState {
    fn facing(&self) -> u32 {
        self.contrib[1 - self.to_act].saturating_sub(self.contrib[self.to_act])
    }

    fn moves(&self) -> Vec<Move> {
        let mut moves = Vec::with_capacity(3);
        if self.facing() > 0 {
            moves.push(Move::Fold);
        }
        moves.push(Move::Call);
        if self.raises < MAX_RAISES {
            moves.push(Move::Raise);
        }
        moves
    }

    /// Strength of a hand: pairs beat everything, then rank.
    fn score(&self, player: usize) -> u8 {
        let rank = self.hole[player] / 2;
        if rank == self.board / 2 {
            10 + rank
        } else {
            rank
        }
    }
}

impl Game for Leduc {
    type State = LeducState;

    fn root(&self) -> LeducState {
        LeducState {
            hole: [NONE; 2],
            board: NONE,
            round: 0,
            to_act: 0,
            contrib: [1, 1],
            raises: 0,
            acts: 0,
            folded: NONE,
            history: String::new(),
        }
    }

    fn kind(&self, state: &LeducState) -> NodeKind {
        if state.folded != NONE || state.round == 2 {
            NodeKind::Terminal
        } else if state.hole.contains(&NONE) || (state.round == 1 && state.board == NONE) {
            NodeKind::Chance
        } else {
            NodeKind::Player(state.to_act)
        }
    }

    fn utility(&self, state: &LeducState, player: usize) -> f64 {
        let first = if state.folded != NONE {
            let loser = usize::from(state.folded);
            let lost = f64::from(state.contrib[loser]);
            if loser == 0 {
                -lost
            } else {
                lost
            }
        } else {
            let stake = f64::from(state.contrib[0]);
            match state.score(0).cmp(&state.score(1)) {
                std::cmp::Ordering::Greater => stake,
                std::cmp::Ordering::Less => -stake,
                std::cmp::Ordering::Equal => 0.0,
            }
        };
        if player == 0 {
            first
        } else {
            -first
        }
    }

    fn chance_outcomes(&self, state: &LeducState) -> Vec<(LeducState, f64)> {
        let free: Vec<u8> = (0..DECK)
            .filter(|c| !state.hole.contains(c) && state.board != *c)
            .collect();
        let p = 1.0 / free.len() as f64;
        free.into_iter()
            .map(|c| {
                let mut next = state.clone();
                if next.hole[0] == NONE {
                    next.hole[0] = c;
                } else if next.hole[1] == NONE {
                    next.hole[1] = c;
                } else {
                    next.board = c;
                }
                (next, p)
            })
            .collect()
    }

    fn num_actions(&self, state: &LeducState) -> usize {
        state.moves().len()
    }

    fn apply(&self, state: &LeducState, action: usize) -> LeducState {
        let mut next = state.clone();
        let me = state.to_act;
        let other = 1 - me;
        let chosen = state.moves()[action];
        next.acts += 1;
        match chosen {
            Move::Fold => {
                next.folded = me as u8;
                next.history.push('f');
            }
            Move::Call => {
                let facing = state.facing();
                next.contrib[me] += facing;
                next.history.push('c');
                if facing > 0 || next.acts >= 2 {
                    next.round += 1;
                    next.raises = 0;
                    next.acts = 0;
                    next.to_act = 0;
                    next.history.push('/');
                } else {
                    next.to_act = other;
                }
            }
            Move::Raise => {
                let bet = if state.round == 0 { 2 } else { 4 };
                next.contrib[me] = state.contrib[other] + bet;
                next.raises += 1;
                next.history.push('r');
                next.to_act = other;
            }
        }
        next
    }

    fn info_set(&self, state: &LeducState) -> String {
        let board = if state.board == NONE {
            '-'
        } else {
            char::from(b'0' + state.board / 2)
        };
        format!(
            "{}:{}:{}",
            state.hole[state.to_act] / 2,
            board,
            state.history
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state after both cards are dealt, with explicit cards, ready for play.
    fn start(hole: [u8; 2], board: u8) -> LeducState {
        let mut s = Leduc.root();
        s.hole = hole;
        s.board = board;
        s
    }

    fn play(mut s: LeducState, moves: &[Move]) -> LeducState {
        for m in moves {
            let index = s.moves().iter().position(|x| x == m);
            assert!(index.is_some(), "{m:?} not legal at {:?}", s.history);
            s = Leduc.apply(&s, index.unwrap_or(0));
        }
        s
    }

    #[test]
    fn fold_loses_the_chips_put_in() {
        let s = play(start([0, 2], NONE), &[Move::Raise, Move::Fold]);
        assert_eq!(Leduc.kind(&s), NodeKind::Terminal);
        assert_eq!(Leduc.utility(&s, 1), -1.0);
        assert_eq!(Leduc.utility(&s, 0), 1.0);
    }

    #[test]
    fn round_one_check_check_leads_to_a_chance_node() {
        let s = play(start([0, 2], NONE), &[Move::Call, Move::Call]);
        assert_eq!(s.round, 1);
        assert_eq!(Leduc.kind(&s), NodeKind::Chance);
        let outcomes = Leduc.chance_outcomes(&s);
        assert_eq!(outcomes.len(), 4);
        assert!((outcomes.iter().map(|(_, p)| p).sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn raise_cap_and_fold_legality() {
        let s = start([0, 2], NONE);
        assert_eq!(s.moves(), vec![Move::Call, Move::Raise]);
        let s = play(s, &[Move::Raise]);
        assert_eq!(s.moves(), vec![Move::Fold, Move::Call, Move::Raise]);
        let s = play(s, &[Move::Raise]);
        assert_eq!(
            s.moves(),
            vec![Move::Fold, Move::Call],
            "two raises is the cap"
        );
    }

    #[test]
    fn bet_sizes_are_two_then_four() {
        let s = play(start([0, 2], NONE), &[Move::Raise, Move::Call]);
        assert_eq!(s.contrib, [3, 3]);
        let mut s = s;
        s.board = 5;
        let s = play(s, &[Move::Raise, Move::Call]);
        assert_eq!(s.contrib, [7, 7]);
        assert_eq!(Leduc.kind(&s), NodeKind::Terminal);
    }

    #[test]
    fn showdown_pair_beats_higher_rank_and_ties_split() {
        // Player 0 holds a jack (cards 0, 1) and pairs the board jack; player 1 holds the king.
        let s = play(
            start([0, 4], 1),
            &[Move::Call, Move::Call, Move::Call, Move::Call],
        );
        assert_eq!(Leduc.utility(&s, 0), 1.0);
        // Same ranks tie.
        let t = play(
            start([0, 1], 4),
            &[Move::Call, Move::Call, Move::Call, Move::Call],
        );
        assert_eq!(Leduc.utility(&t, 0), 0.0);
        // Higher rank wins when nobody pairs.
        let u = play(
            start([2, 0], 4),
            &[Move::Call, Move::Call, Move::Call, Move::Call],
        );
        assert_eq!(Leduc.utility(&u, 0), 1.0);
    }

    #[test]
    fn information_set_hides_the_opponent_card() {
        let a = start([0, 2], NONE);
        let b = start([0, 4], NONE);
        assert_eq!(Leduc.info_set(&a), Leduc.info_set(&b));
        assert_eq!(Leduc.info_set(&a), "0:-:");
    }
}
