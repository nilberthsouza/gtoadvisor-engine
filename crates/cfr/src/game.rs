//! The interface a game must offer to be solved.

/// What a state is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// The game is over; [`Game::utility`] is defined.
    Terminal,
    /// Nature moves; [`Game::chance_outcomes`] is defined.
    Chance,
    /// Player `0` or `1` chooses among [`Game::num_actions`] actions.
    Player(usize),
}

/// A two-player zero-sum extensive-form game with perfect recall.
///
/// Utilities of the two players must sum to zero at every terminal state. Two states of the same
/// player with the same [`Game::info_set`] key must offer the same number of actions, and the key
/// must encode everything that player has observed (perfect recall).
pub trait Game {
    /// A node of the game tree.
    type State: Clone;

    /// The first state, before anything happened.
    fn root(&self) -> Self::State;

    /// Kind of `state`.
    fn kind(&self, state: &Self::State) -> NodeKind;

    /// Payoff of `player` at a terminal state.
    fn utility(&self, state: &Self::State, player: usize) -> f64;

    /// Outcomes of a chance node with their probabilities (summing to 1).
    fn chance_outcomes(&self, state: &Self::State) -> Vec<(Self::State, f64)>;

    /// Number of actions at a player node.
    fn num_actions(&self, state: &Self::State) -> usize;

    /// State reached by taking action `action` (`0..num_actions`) at a player node.
    fn apply(&self, state: &Self::State, action: usize) -> Self::State;

    /// Key of the information set the acting player is in.
    fn info_set(&self, state: &Self::State) -> String;
}
