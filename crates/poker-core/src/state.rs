use crate::{positions_for, Position, Street};
use cards::{Card, CardSet};
use engine_core::{EngineError, Result};
use serde::{Deserialize, Serialize};

/// A player's decision. Amounts are chips and mean "total committed on this street after the
/// action" (so `Raise(3000)` makes the player's street total 3000), never an increment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Give up the hand. Only legal when facing a bet.
    Fold,
    /// Pass. Only legal when nothing is owed.
    Check,
    /// Match the current bet (for less when the stack is short).
    Call,
    /// First wager of a street, to this total.
    Bet(u64),
    /// Raise over an existing bet, to this total.
    Raise(u64),
}

/// One seat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    /// Table position.
    pub position: Position,
    /// Chips behind.
    pub stack: u64,
    /// Chips put in on the current street.
    pub street_commit: u64,
    /// Has folded.
    pub folded: bool,
    /// Has acted since the street opened.
    pub acted: bool,
}

impl Player {
    /// Still in the hand and able to act (not folded, not all-in).
    pub const fn is_active(&self) -> bool {
        !self.folded && self.stack > 0
    }
}

/// Where the hand is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A player must act (see [`BettingState::to_act`]).
    Betting,
    /// The betting round is over; deal the cards of this street with [`BettingState::deal`].
    AwaitingBoard(Street),
    /// All cards are out and the betting is over; the hand goes to showdown.
    Showdown,
    /// Everyone else folded; the player at this index wins the pot.
    Complete(usize),
}

/// The state of one hand's betting. Every transition validates its input and leaves the state
/// untouched on error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BettingState {
    players: Vec<Player>,
    street: Street,
    board: Vec<Card>,
    pot_base: u64,
    current_bet: u64,
    last_raise: u64,
    to_act: usize,
    phase: Phase,
    big_blind: u64,
    street_start: usize,
    postflop_start: usize,
    history: Vec<(usize, Action)>,
    aggressions: u32,
    initial_total: u64,
    /// The current bet when each player last acted this street (0 before acting). A player who
    /// acted may raise again only if the bet has grown by a full raise since (see `can_raise`).
    marks: Vec<u64>,
}

fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(EngineError::invalid_request(msg))
}

impl BettingState {
    /// A hand from the first preflop action. `stacks` are in preflop acting order
    /// (see [`positions_for`]); blinds are posted automatically, short stacks going all-in.
    pub fn new_preflop(stacks: &[u64], small_blind: u64, big_blind: u64) -> Result<BettingState> {
        BettingState::new_preflop_with_ante(stacks, small_blind, big_blind, 0)
    }

    /// Like [`BettingState::new_preflop`], with every player posting `ante` chips (or their whole
    /// stack if shorter) into the pot as dead money before the blinds.
    pub fn new_preflop_with_ante(
        stacks: &[u64],
        small_blind: u64,
        big_blind: u64,
        ante: u64,
    ) -> Result<BettingState> {
        let n = stacks.len();
        let Some(positions) = positions_for(n) else {
            return err(format!("{n} players is not supported (2 to 9)"));
        };
        if big_blind == 0 || small_blind == 0 || small_blind > big_blind {
            return err("blinds must satisfy 0 < small blind <= big blind");
        }
        if stacks.contains(&0) {
            return err("every stack must be positive");
        }
        let players: Vec<Player> = positions
            .iter()
            .zip(stacks)
            .map(|(&position, &stack)| Player {
                position,
                stack,
                street_commit: 0,
                folded: false,
                acted: false,
            })
            .collect();
        let (sb_idx, bb_idx) = if n == 2 { (0, 1) } else { (n - 2, n - 1) };
        let mut state = BettingState {
            initial_total: stacks.iter().sum(),
            players,
            street: Street::Preflop,
            board: Vec::new(),
            pot_base: 0,
            current_bet: 0,
            last_raise: big_blind,
            to_act: 0,
            phase: Phase::Betting,
            big_blind,
            street_start: 0,
            postflop_start: if n == 2 { 1 } else { n - 2 },
            history: Vec::new(),
            aggressions: 0,
            marks: vec![0; n],
        };
        let antes: u64 = state
            .players
            .iter_mut()
            .map(|p| {
                let paid = ante.min(p.stack);
                p.stack -= paid;
                paid
            })
            .sum();
        state.pot_base += antes;
        state.post(sb_idx, small_blind);
        state.post(bb_idx, big_blind);
        state.current_bet = state
            .players
            .iter()
            .map(|p| p.street_commit)
            .max()
            .unwrap_or(0);
        state.open_round();
        Ok(state)
    }

    /// A hand that starts on `street` (flop, turn or river) with a given pot, as solver requests
    /// do. `players` must be listed in acting order for this street (first to act first).
    pub fn new_postflop(
        street: Street,
        board: &[Card],
        pot: u64,
        players: &[(Position, u64)],
        big_blind: u64,
    ) -> Result<BettingState> {
        if street == Street::Preflop {
            return err("new_postflop needs flop, turn or river");
        }
        if board.len() != street.board_len() {
            return err(format!(
                "{street:?} needs {} board cards, got {}",
                street.board_len(),
                board.len()
            ));
        }
        CardSet::from_cards(board)?;
        if !(2..=9).contains(&players.len()) {
            return err("postflop spots need 2 to 9 players");
        }
        for (i, (pos, stack)) in players.iter().enumerate() {
            if *stack == 0 {
                return err(format!("stack of {pos} must be positive"));
            }
            if players[..i].iter().any(|(p, _)| p == pos) {
                return err(format!("position {pos} appears twice"));
            }
        }
        if big_blind == 0 {
            return err("big blind must be positive");
        }
        let seats: Vec<Player> = players
            .iter()
            .map(|&(position, stack)| Player {
                position,
                stack,
                street_commit: 0,
                folded: false,
                acted: false,
            })
            .collect();
        let mut state = BettingState {
            initial_total: pot + players.iter().map(|p| p.1).sum::<u64>(),
            players: seats,
            street,
            board: board.to_vec(),
            pot_base: pot,
            current_bet: 0,
            last_raise: big_blind,
            to_act: 0,
            phase: Phase::Betting,
            big_blind,
            street_start: 0,
            postflop_start: 0,
            history: Vec::new(),
            aggressions: 0,
            marks: vec![0; players.len()],
        };
        state.open_round();
        Ok(state)
    }

    // ---- read access -------------------------------------------------------------------------

    /// Seats, in preflop acting order (or the order given to `new_postflop`).
    pub fn players(&self) -> &[Player] {
        &self.players
    }
    /// Current street.
    pub const fn street(&self) -> Street {
        self.street
    }
    /// Board cards dealt so far.
    pub fn board(&self) -> &[Card] {
        &self.board
    }
    /// Chips in the middle, including this street's bets.
    pub fn pot(&self) -> u64 {
        self.pot_base + self.players.iter().map(|p| p.street_commit).sum::<u64>()
    }
    /// Highest street total any player has put in.
    pub const fn current_bet(&self) -> u64 {
        self.current_bet
    }
    /// Index of the player to act (meaningful in [`Phase::Betting`]).
    pub const fn to_act(&self) -> usize {
        self.to_act
    }
    /// Phase.
    pub const fn phase(&self) -> Phase {
        self.phase
    }
    /// Big blind in chips.
    pub const fn big_blind(&self) -> u64 {
        self.big_blind
    }
    /// Bets and raises made on the current street (posted blinds do not count). Resets when a
    /// new street opens.
    pub const fn aggressions(&self) -> u32 {
        self.aggressions
    }
    /// Size of the last full raise, which is also the minimum raise increment.
    pub const fn last_raise(&self) -> u64 {
        self.last_raise
    }
    /// Whether player `i` may raise now. A player who has not acted on this street always may. One
    /// who has acted may only if the bet has grown by at least a full raise since their last
    /// action, counting several short all-ins together; a lone short all-in does not reopen the
    /// betting for them (they may call or fold). Chips behind are checked separately.
    pub fn can_raise(&self, i: usize) -> bool {
        match (self.players.get(i), self.marks.get(i)) {
            (Some(p), Some(mark)) => {
                !p.acted || self.current_bet.saturating_sub(*mark) >= self.last_raise
            }
            _ => false,
        }
    }
    /// Actions taken so far as `(player index, action)`.
    pub fn history(&self) -> &[(usize, Action)] {
        &self.history
    }
    /// Chips the player to act needs to add to call.
    pub fn to_call(&self) -> u64 {
        self.current_bet - self.players[self.to_act].street_commit
    }
    /// Chips in play at the start; stacks plus pot always equal this.
    pub const fn initial_total(&self) -> u64 {
        self.initial_total
    }

    /// Verify the conservation and consistency invariants.
    pub fn check_invariants(&self) -> Result<()> {
        let total: u64 = self.players.iter().map(|p| p.stack).sum::<u64>() + self.pot();
        if total != self.initial_total {
            return err(format!(
                "chips not conserved: {total} != {}",
                self.initial_total
            ));
        }
        let max = self
            .players
            .iter()
            .map(|p| p.street_commit)
            .max()
            .unwrap_or(0);
        if max != self.current_bet {
            return err("current bet differs from the largest street commitment");
        }
        if self.to_act >= self.players.len() {
            return err("to_act out of range");
        }
        Ok(())
    }

    // ---- transitions -------------------------------------------------------------------------

    /// Apply the action of the player to act. On error the state is unchanged.
    pub fn apply(&mut self, action: Action) -> Result<()> {
        let mut next = self.clone();
        next.apply_inner(action)?;
        next.check_invariants()?;
        *self = next;
        Ok(())
    }

    /// Deal the cards of the street announced by [`Phase::AwaitingBoard`].
    pub fn deal(&mut self, cards: &[Card]) -> Result<()> {
        let Phase::AwaitingBoard(street) = self.phase else {
            return err("no cards are due now");
        };
        if cards.len() != street.cards_dealt() {
            return err(format!(
                "{street:?} needs {} cards, got {}",
                street.cards_dealt(),
                cards.len()
            ));
        }
        let mut seen = CardSet::from_cards(&self.board)?;
        for &c in cards {
            if !seen.insert(c) {
                return err(format!("card {c} is already on the board"));
            }
        }
        self.board.extend_from_slice(cards);
        self.street = street;
        self.street_start = self.postflop_start;
        self.open_round();
        Ok(())
    }

    fn apply_inner(&mut self, action: Action) -> Result<()> {
        if self.phase != Phase::Betting {
            return err("the betting round is not open");
        }
        let i = self.to_act;
        let stack = self.players[i].stack;
        let commit = self.players[i].street_commit;
        let to_call = self.current_bet - commit;
        match action {
            Action::Fold => {
                if to_call == 0 {
                    return err("cannot fold when a check is available");
                }
                self.players[i].folded = true;
            }
            Action::Check => {
                if to_call > 0 {
                    return err("cannot check when facing a bet");
                }
            }
            Action::Call => {
                if to_call == 0 {
                    return err("nothing to call");
                }
                self.commit_chips(i, to_call.min(stack));
            }
            Action::Bet(to) => {
                if self.current_bet > 0 {
                    return err("there is already a bet; use raise");
                }
                if to == 0 || to > stack {
                    return err(format!("bet {to} must be between 1 and the stack {stack}"));
                }
                if to < self.big_blind && to != stack {
                    return err(format!("bet {to} is below the minimum {}", self.big_blind));
                }
                self.commit_chips(i, to);
                self.current_bet = to;
                self.aggressions += 1;
                if to >= self.big_blind {
                    self.last_raise = to;
                }
            }
            Action::Raise(to) => {
                if self.current_bet == 0 {
                    return err("there is no bet to raise; use bet");
                }
                if !self.can_raise(i) {
                    return err("betting was not reopened: a short all-in does not allow a raise");
                }
                let max_to = commit + stack;
                if to <= self.current_bet {
                    return err(format!(
                        "raise to {to} must exceed the current bet {}",
                        self.current_bet
                    ));
                }
                if to > max_to {
                    return err(format!("raise to {to} exceeds the stack (max {max_to})"));
                }
                let increment = to - self.current_bet;
                if increment < self.last_raise && to != max_to {
                    return err(format!(
                        "raise increment {increment} is below the minimum {}",
                        self.last_raise
                    ));
                }
                self.commit_chips(i, to - commit);
                if increment >= self.last_raise {
                    self.last_raise = increment;
                }
                self.current_bet = to;
                self.aggressions += 1;
            }
        }
        self.players[i].acted = true;
        self.marks[i] = self.current_bet;
        self.history.push((i, action));

        let live: Vec<usize> = (0..self.players.len())
            .filter(|&k| !self.players[k].folded)
            .collect();
        if let [winner] = live.as_slice() {
            self.phase = Phase::Complete(*winner);
            return Ok(());
        }
        match self.next_needing_action(Some(i)) {
            Some(next) => self.to_act = next,
            None => self.close_round(),
        }
        Ok(())
    }

    fn post(&mut self, i: usize, amount: u64) {
        let paid = amount.min(self.players[i].stack);
        self.commit_chips(i, paid);
    }

    fn commit_chips(&mut self, i: usize, amount: u64) {
        let p = &mut self.players[i];
        p.stack -= amount;
        p.street_commit += amount;
    }

    fn active_count(&self) -> usize {
        self.players.iter().filter(|p| p.is_active()).count()
    }

    fn needs_action(&self, i: usize) -> bool {
        let p = &self.players[i];
        p.is_active()
            && (p.street_commit < self.current_bet || (!p.acted && self.active_count() >= 2))
    }

    fn next_needing_action(&self, after: Option<usize>) -> Option<usize> {
        let n = self.players.len();
        match after {
            None => (0..n)
                .map(|k| (self.street_start + k) % n)
                .find(|&i| self.needs_action(i)),
            Some(s) => (1..=n).map(|k| (s + k) % n).find(|&i| self.needs_action(i)),
        }
    }

    /// Start betting on the current street, or skip it when nobody can act.
    fn open_round(&mut self) {
        match self.next_needing_action(None) {
            Some(i) => {
                self.to_act = i;
                self.phase = Phase::Betting;
            }
            None => self.close_round(),
        }
    }

    /// End the street: return any uncalled bet, move bets into the pot, announce what is next.
    fn close_round(&mut self) {
        let (mut top, mut second, mut top_idx) = (0u64, 0u64, None);
        for (i, p) in self.players.iter().enumerate() {
            if p.street_commit > top {
                second = top;
                top = p.street_commit;
                top_idx = Some(i);
            } else if p.street_commit > second {
                second = p.street_commit;
            }
        }
        if let (true, Some(i)) = (top > second, top_idx) {
            self.players[i].stack += top - second;
            self.players[i].street_commit = second;
        }
        self.pot_base += self.players.iter().map(|p| p.street_commit).sum::<u64>();
        for p in &mut self.players {
            p.street_commit = 0;
            p.acted = false;
        }
        self.marks.fill(0);
        self.current_bet = 0;
        self.aggressions = 0;
        self.last_raise = self.big_blind;
        self.phase = match self.street.next() {
            Some(next) => Phase::AwaitingBoard(next),
            None => Phase::Showdown,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Position::*;

    fn cards(list: &[&str]) -> Vec<Card> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    fn hu() -> BettingState {
        BettingState::new_preflop(&[100_000, 100_000], 500, 1000).unwrap()
    }

    #[test]
    fn heads_up_blinds_and_first_actor() {
        let s = hu();
        assert_eq!(s.players()[0].position, Btn);
        assert_eq!(s.players()[0].street_commit, 500);
        assert_eq!(s.players()[1].street_commit, 1000);
        assert_eq!(s.pot(), 1500);
        assert_eq!((s.to_act(), s.to_call()), (0, 500));
        s.check_invariants().unwrap();
    }

    #[test]
    fn limp_gives_the_big_blind_an_option_then_flop_is_dealt() {
        let mut s = hu();
        s.apply(Action::Call).unwrap();
        assert_eq!((s.phase(), s.to_act()), (Phase::Betting, 1));
        s.apply(Action::Check).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Flop));
        assert_eq!(s.pot(), 2000);
        s.deal(&cards(&["As", "Kd", "7h"])).unwrap();
        assert_eq!((s.phase(), s.street()), (Phase::Betting, Street::Flop));
        assert_eq!(
            s.to_act(),
            1,
            "the big blind acts first after the flop heads-up"
        );
    }

    #[test]
    fn illegal_actions_are_rejected_and_leave_state_unchanged() {
        let mut s = hu();
        let before = s.clone();
        for bad in [
            Action::Check,
            Action::Bet(2000),
            Action::Raise(500),
            Action::Raise(1000),
            Action::Raise(1500),
            Action::Raise(100_001),
        ] {
            assert!(s.apply(bad).is_err(), "{bad:?}");
            assert_eq!(s, before);
        }
        s.apply(Action::Call).unwrap();
        s.apply(Action::Check).unwrap();
        s.deal(&cards(&["2c", "3d", "4h"])).unwrap();
        assert!(
            s.apply(Action::Fold).is_err(),
            "no fold when a check is free"
        );
        assert!(s.apply(Action::Call).is_err());
        assert!(s.apply(Action::Raise(2000)).is_err(), "no bet to raise");
        assert!(s.apply(Action::Bet(500)).is_err(), "below the minimum bet");
        assert!(s.apply(Action::Bet(0)).is_err());
    }

    #[test]
    fn min_raise_follows_the_last_raise_size() {
        let mut s = hu();
        s.apply(Action::Raise(3000)).unwrap(); // increment 2000
        assert!(s.apply(Action::Raise(4000)).is_err()); // increment 1000 < 2000
        s.apply(Action::Raise(5000)).unwrap(); // increment 2000
        assert_eq!(s.to_call(), 2000);
        s.apply(Action::Call).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Flop));
        assert_eq!(s.pot(), 10_000);
    }

    #[test]
    fn aggressions_count_bets_and_raises_and_reset_each_street() {
        let mut s = hu();
        assert_eq!(s.aggressions(), 0, "blinds are not aggressions");
        s.apply(Action::Raise(3000)).unwrap();
        s.apply(Action::Raise(9000)).unwrap();
        assert_eq!(s.aggressions(), 2);
        s.apply(Action::Call).unwrap();
        assert_eq!(s.aggressions(), 0, "a new street starts at zero");
        s.deal(&cards(&["As", "Kd", "7h"])).unwrap();
        s.apply(Action::Bet(3000)).unwrap();
        assert_eq!(s.aggressions(), 1);
        assert_eq!(s.last_raise(), 3000);
    }

    #[test]
    fn antes_are_dead_money_and_chips_stay_conserved() {
        let s = BettingState::new_preflop_with_ante(&[100_000, 100_000], 500, 1000, 100).unwrap();
        assert_eq!(s.pot(), 200 + 1500);
        assert_eq!(s.players()[0].stack, 100_000 - 100 - 500);
        assert_eq!(s.to_call(), 500, "antes do not change what is owed");
        s.check_invariants().unwrap();
        // A stack shorter than the ante posts what it has and is all-in.
        let short = BettingState::new_preflop_with_ante(&[50, 100_000], 500, 1000, 100).unwrap();
        short.check_invariants().unwrap();
        assert_eq!(short.players()[0].stack, 0);
    }

    #[test]
    fn fold_ends_the_hand() {
        let mut s = hu();
        s.apply(Action::Fold).unwrap();
        assert_eq!(s.phase(), Phase::Complete(1));
        assert!(s.apply(Action::Check).is_err());
        s.check_invariants().unwrap();
    }

    #[test]
    fn uncalled_bet_is_returned_and_runout_skips_betting() {
        let board = cards(&["As", "Kd", "7h"]);
        let mut s = BettingState::new_postflop(
            Street::Flop,
            &board,
            2000,
            &[(Bb, 10_000), (Btn, 3000)],
            1000,
        )
        .unwrap();
        s.apply(Action::Bet(10_000)).unwrap();
        s.apply(Action::Call).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Turn));
        assert_eq!(
            s.players()[0].stack,
            7000,
            "7000 of the bet was never called"
        );
        assert_eq!(s.pot(), 8000);
        s.deal(&cards(&["2c"])).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::River));
        s.deal(&cards(&["9s"])).unwrap();
        assert_eq!(s.phase(), Phase::Showdown);
        assert_eq!(s.board().len(), 5);
        s.check_invariants().unwrap();
    }

    #[test]
    fn short_all_in_below_a_big_blind_is_allowed_but_other_short_bets_are_not() {
        let board = cards(&["As", "Kd", "7h"]);
        let mut s =
            BettingState::new_postflop(Street::Flop, &board, 2000, &[(Bb, 600), (Btn, 5000)], 1000)
                .unwrap();
        assert!(s.apply(Action::Bet(300)).is_err());
        s.apply(Action::Bet(600)).unwrap();
        s.apply(Action::Call).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Turn));
    }

    #[test]
    fn short_blind_all_in_refunds_the_excess() {
        let s = BettingState::new_preflop(&[5000, 300], 500, 1000).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Flop));
        assert_eq!(
            s.players()[0].stack,
            4700,
            "200 of the small blind was uncalled"
        );
        assert_eq!(s.pot(), 600);
        s.check_invariants().unwrap();
    }

    #[test]
    fn three_handed_order() {
        let mut s = BettingState::new_preflop(&[100_000; 3], 500, 1000).unwrap();
        assert_eq!((s.players()[0].position, s.to_act()), (Btn, 0));
        s.apply(Action::Call).unwrap();
        s.apply(Action::Call).unwrap();
        s.apply(Action::Check).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Flop));
        s.deal(&cards(&["As", "Kd", "7h"])).unwrap();
        assert_eq!(s.players()[s.to_act()].position, Sb);
        s.apply(Action::Check).unwrap();
        assert_eq!(s.players()[s.to_act()].position, Bb);
        s.apply(Action::Check).unwrap();
        assert_eq!(s.players()[s.to_act()].position, Btn);
    }

    #[test]
    fn deal_validates_count_duplicates_and_timing() {
        let mut s = hu();
        assert!(
            s.deal(&cards(&["As", "Kd", "7h"])).is_err(),
            "betting still open"
        );
        s.apply(Action::Call).unwrap();
        s.apply(Action::Check).unwrap();
        assert!(s.deal(&cards(&["As", "Kd"])).is_err());
        assert!(s.deal(&cards(&["As", "Kd", "As"])).is_err());
        s.deal(&cards(&["As", "Kd", "7h"])).unwrap();
        s.apply(Action::Check).unwrap();
        s.apply(Action::Check).unwrap();
        assert!(
            s.deal(&cards(&["As"])).is_err(),
            "duplicate of a board card"
        );
        s.deal(&cards(&["2s"])).unwrap();
    }

    #[test]
    fn constructors_reject_bad_input() {
        assert!(BettingState::new_preflop(&[1000], 500, 1000).is_err());
        assert!(BettingState::new_preflop(&[1000; 10], 500, 1000).is_err());
        assert!(BettingState::new_preflop(&[1000, 0], 500, 1000).is_err());
        assert!(BettingState::new_preflop(&[1000, 1000], 0, 1000).is_err());
        assert!(BettingState::new_preflop(&[1000, 1000], 1500, 1000).is_err());
        let flop = cards(&["As", "Kd", "7h"]);
        assert!(
            BettingState::new_postflop(Street::Preflop, &[], 0, &[(Bb, 1), (Btn, 1)], 1).is_err()
        );
        assert!(
            BettingState::new_postflop(Street::Turn, &flop, 0, &[(Bb, 1), (Btn, 1)], 1).is_err()
        );
        assert!(BettingState::new_postflop(
            Street::Flop,
            &cards(&["As", "As", "7h"]),
            0,
            &[(Bb, 1), (Btn, 1)],
            1
        )
        .is_err());
        assert!(
            BettingState::new_postflop(Street::Flop, &flop, 0, &[(Bb, 1), (Bb, 1)], 1).is_err()
        );
        assert!(BettingState::new_postflop(Street::Flop, &flop, 0, &[(Bb, 1)], 1).is_err());
        assert!(
            BettingState::new_postflop(Street::Flop, &flop, 0, &[(Bb, 0), (Btn, 1)], 1).is_err()
        );
    }

    #[test]
    fn river_start_goes_to_showdown_after_checks() {
        let board = cards(&["As", "Kd", "7h", "2c", "9s"]);
        let mut s = BettingState::new_postflop(
            Street::River,
            &board,
            6000,
            &[(Bb, 50_000), (Btn, 50_000)],
            1000,
        )
        .unwrap();
        s.apply(Action::Check).unwrap();
        s.apply(Action::Bet(3000)).unwrap();
        s.apply(Action::Raise(9000)).unwrap();
        s.apply(Action::Call).unwrap();
        assert_eq!(s.phase(), Phase::Showdown);
        assert_eq!(s.pot(), 6000 + 18_000);
    }

    // ---- reopened betting after a short all-in (issue 49) ------------------------------------

    #[test]
    fn a_lone_short_all_in_does_not_reopen_betting() {
        let mut s = BettingState::new_preflop(&[100_000, 2_500], 500, 1000).unwrap();
        s.apply(Action::Raise(2000)).unwrap(); // full raise of 1000
        s.apply(Action::Raise(2500)).unwrap(); // all-in, only 500 more: short
        assert_eq!(
            s.last_raise(),
            1000,
            "a short raise leaves the minimum alone"
        );
        assert_eq!(s.to_act(), 0);
        assert!(!s.can_raise(0));
        let before = s.clone();
        assert!(s.apply(Action::Raise(5000)).is_err());
        assert_eq!(s, before, "a rejected raise leaves the state unchanged");
        s.apply(Action::Call).unwrap();
        assert_eq!(s.phase(), Phase::AwaitingBoard(Street::Flop));
        assert_eq!(s.pot(), 5000);
    }

    #[test]
    fn a_player_who_has_not_acted_may_still_raise_over_a_short_all_in() {
        let mut s = BettingState::new_preflop(&[100_000, 2_600, 100_000], 500, 1000).unwrap();
        s.apply(Action::Raise(2000)).unwrap(); // button, full raise
        s.apply(Action::Raise(2600)).unwrap(); // small blind all-in, 600 more: short
        assert_eq!(s.to_act(), 2);
        assert!(s.can_raise(2), "the big blind has not acted yet");
        s.apply(Action::Raise(3600)).unwrap(); // a full raise of 1000 over 2600
        assert_eq!(s.last_raise(), 1000);
        assert!(s.can_raise(0), "a full raise reopens it for the button");
    }

    #[test]
    fn short_all_ins_that_add_up_to_a_full_raise_reopen_betting() {
        let mut s = BettingState::new_preflop(&[100_000, 2_600, 3_000], 500, 1000).unwrap();
        s.apply(Action::Raise(2000)).unwrap(); // button, full raise
        s.apply(Action::Raise(2600)).unwrap(); // +600, short
        s.apply(Action::Raise(3000)).unwrap(); // +400, short: 1000 over the button's bet in all
        assert_eq!(s.to_act(), 0);
        assert!(s.can_raise(0), "600 + 400 is a full raise of 1000");
    }

    #[test]
    fn a_call_after_a_short_all_in_leaves_the_button_closed() {
        let mut s = BettingState::new_preflop(&[100_000, 2_600, 100_000], 500, 1000).unwrap();
        s.apply(Action::Raise(2000)).unwrap();
        s.apply(Action::Raise(2600)).unwrap(); // short
        s.apply(Action::Call).unwrap(); // big blind just calls
        assert_eq!(s.to_act(), 0);
        assert!(!s.can_raise(0), "only 600 more than the button's bet");
        assert!(s.apply(Action::Raise(5000)).is_err());
        s.apply(Action::Call).unwrap();
    }

    #[test]
    fn a_short_all_in_bet_does_not_reopen_betting_for_a_player_who_checked() {
        let board = cards(&["As", "Kd", "7h"]);
        let mut s = BettingState::new_postflop(
            Street::Flop,
            &board,
            2000,
            &[(Bb, 100_000), (Btn, 400)],
            1000,
        )
        .unwrap();
        s.apply(Action::Check).unwrap();
        s.apply(Action::Bet(400)).unwrap(); // all-in below the minimum bet
        assert_eq!(s.last_raise(), 1000);
        assert!(!s.can_raise(0));
        assert!(s.apply(Action::Raise(1500)).is_err());
        s.apply(Action::Call).unwrap();
    }

    #[test]
    fn a_new_street_resets_who_may_raise() {
        let mut s = hu();
        s.apply(Action::Call).unwrap();
        s.apply(Action::Check).unwrap();
        s.deal(&cards(&["2c", "3d", "4h"])).unwrap();
        assert!(s.can_raise(0) && s.can_raise(1));
        s.apply(Action::Bet(1000)).unwrap();
        assert!(
            s.can_raise(0),
            "the other player has not acted on this street"
        );
    }
}
