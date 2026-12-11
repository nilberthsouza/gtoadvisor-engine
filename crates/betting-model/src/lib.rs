//! What a solver may do at a decision: the set of actions a configuration offers, and rake.
//!
//! `poker-core` decides what is *legal*; this crate decides which of the legal actions the
//! *model* offers. Nothing about a betting structure is hardcoded: sizes, the number of raises
//! allowed, all-in rules and open limping all come from [`BettingConfig`]. The same code serves
//! the preflop tree (M04) and the postflop tree (M06).
//!
//! Every action [`legal_actions`] returns is accepted by `BettingState::apply` (tested by fuzzing).

mod config;
mod legal;
mod rake;

pub use config::{BettingConfig, SizeSpec};
pub use legal::legal_actions;
pub use rake::RakeConfig;
