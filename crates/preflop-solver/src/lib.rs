//! Heads-up preflop solver.
//!
//! Design and open decisions: `docs/PREFLOP_SOLVER.md`. This slice holds the hand abstraction:
//! how often each pair of the 169 hand classes can be dealt ([`Matchups`]) and how much equity
//! one class has against another ([`pair_equity`], [`EquityMatrix`]). Equity is a showdown share,
//! not a strategy and not an EV.

mod matchups;

pub use matchups::{pair_equity, EquityMatrix, Matchups, PairEquity};
