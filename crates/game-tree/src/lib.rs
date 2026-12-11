//! Betting trees: every sequence of actions a configuration allows, with the chip accounting at
//! the leaves.
//!
//! The tree carries no strategy and no cards. A leaf says who is still in, how much each player
//! put in and what rake applies; turning a leaf into a payoff against a range needs equity (M05)
//! or a postflop subtree (M06). Folds are the exception: their payoff is fixed, see
//! [`TerminalNode::fold_payoffs`].
//!
//! Trees are stored in an arena (`Vec`) and addressed by [`NodeId`]. Node order is deterministic:
//! depth-first, actions in the order `betting_model::legal_actions` returns them.

mod build;
mod tree;

pub use build::{build_preflop_tree, PreflopConfig};
pub use tree::{DecisionNode, GameTree, Node, NodeId, TerminalKind, TerminalNode};
