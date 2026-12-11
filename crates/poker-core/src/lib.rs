//! Poker rules shared by every solver: chips, positions, streets, actions and a betting state
//! machine that rejects illegal moves instead of reaching illegal states.
//!
//! Scope limits of M01 (documented, not hidden):
//! - no hole cards and no showdown evaluation (hand-evaluator, M02; utilities, M06);
//! - no limit/pot-limit; no-limit hold'em only;
//! - a short all-in raise does not change the minimum raise, and the "reopened betting" rule is
//!   not enforced (everyone who faces more chips may still raise). Legal-action generation for
//!   solver trees lives in the betting-model crate (M04).

mod chips;
mod position;
mod state;
mod street;

pub use chips::{bb_to_chips, chips_to_bb, CHIPS_PER_BB};
pub use position::{positions_for, Position};
pub use state::{Action, BettingState, Phase, Player};
pub use street::Street;
