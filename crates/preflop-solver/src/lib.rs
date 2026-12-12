//! Heads-up preflop solver.
//!
//! Design and open decisions: `docs/PREFLOP_SOLVER.md`.
//! - [`Matchups`], [`pair_equity`] and [`EquityMatrix`] are the hand abstraction: how often each
//!   pair of the 169 hand classes can be dealt and how much equity one has against the other.
//!   Equity is a showdown share, not a strategy and not an EV.
//! - [`PreflopSolver`] runs vectorised CFR on a `game_tree::GameTree` for two players.

mod matchups;
mod solve;

pub use matchups::{pair_equity, EquityMatrix, Matchups, PairEquity};
pub use solve::{Evaluation, PreflopSolver, PreflopStrategy};
