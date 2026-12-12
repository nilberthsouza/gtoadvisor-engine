//! Game-agnostic counterfactual regret minimisation.
//!
//! The crate knows nothing about poker. A game implements [`Game`] (states, chance, actions,
//! utilities, information sets); [`Solver`] runs CFR, CFR+ or DCFR on it; [`exploitability`]
//! measures how far a strategy is from equilibrium with an exact best response. Convergence is
//! judged only by exploitability, never by the iteration count.
//!
//! Scope: two-player zero-sum games, full-tree traversal, no sampling. The traversal is
//! deterministic, so no seed is involved until a sampling variant is added.
//!
//! [`games`] holds Kuhn and Leduc poker, used as independent oracles for every solver change.

mod best_response;
mod game;
pub mod games;
mod solver;
mod strategy;

pub use best_response::{best_response_value, expected_value, exploitability};
pub use game::{Game, NodeKind};
pub use solver::{regret_matching, Solver, Variant};
pub use strategy::Strategy;
