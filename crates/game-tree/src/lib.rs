//! Betting trees: every sequence of actions a configuration allows, with the chip accounting at
//! the leaves.
//!
//! The tree carries no strategy and no cards. A leaf says who is still in, how much each player
//! put in and what rake applies; turning a leaf into a payoff against a range needs equity (M05)
//! or a postflop subtree ([`build_postflop_tree`], heads-up). Folds are the exception: their
//! payoff is fixed, see [`TerminalNode::fold_payoffs`].
//!
//! Trees are stored in an arena (`Vec`) and addressed by [`NodeId`]. Node order is deterministic:
//! depth-first, actions in the order `betting_model::legal_actions` returns them.

mod build;
pub mod estimate;
mod postflop;
pub mod presets;
mod runout;
mod spot;
mod tree;

pub use build::{build_preflop_tree, PreflopConfig};
pub use postflop::{
    build_postflop_tree, PostflopConfig, PostflopDecision, PostflopKind, PostflopNode,
    PostflopTerminal, PostflopTree, Seat, Side, Step, StreetBetting,
};
pub use runout::{rename, Coverage, Deal, Deals, Isomorphism};
pub use spot::{showdown_winner, SpotRanges};
pub use tree::{DecisionNode, GameTree, Node, NodeId, TerminalKind, TerminalNode};
