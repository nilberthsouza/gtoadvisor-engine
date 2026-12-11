use engine_core::{EngineError, Result};
use poker_core::{Action, Position};

/// Index of a node in a [`GameTree`].
pub type NodeId = usize;

/// A decision for one player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionNode {
    /// Index of the player to act (position in [`GameTree::positions`]).
    pub player: usize,
    /// Pot when the decision is made, including bets already on the table.
    pub pot: u64,
    /// Chips the player must add to call.
    pub to_call: u64,
    /// Chips the player has behind.
    pub stack: u64,
    /// Actions and the node each leads to, in a fixed order.
    pub edges: Vec<(Action, NodeId)>,
}

/// Why a branch ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    /// Everyone else folded; this player takes the pot.
    Fold {
        /// Index of the winner.
        winner: usize,
    },
    /// Two or more players are in and at most one has chips left to bet: the board runs out and
    /// the pot goes to showdown.
    AllInShowdown,
    /// The street's betting closed with at least two players who can still bet: play continues
    /// on the flop (a postflop subtree, M06).
    Flop,
}

/// A leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalNode {
    /// Why the branch ended.
    pub kind: TerminalKind,
    /// Chips in the pot (every player's contribution, antes included).
    pub pot: u64,
    /// Rake taken from `pot` under the tree's rake configuration.
    pub rake: u64,
    /// Chips each player put in over the hand, by player index.
    pub contributions: Vec<u64>,
    /// Whether each player is still in the hand.
    pub live: Vec<bool>,
}

impl TerminalNode {
    /// Net chips won or lost by each player, for fold leaves only. The winner gets the pot less
    /// rake; everyone's contribution is subtracted. Returns `None` for other leaves.
    pub fn fold_payoffs(&self) -> Option<Vec<i64>> {
        let TerminalKind::Fold { winner } = self.kind else {
            return None;
        };
        let mut out: Vec<i64> = self.contributions.iter().map(|&c| -(c as i64)).collect();
        out[winner] += (self.pot - self.rake) as i64;
        Some(out)
    }
}

/// A tree node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A player decides.
    Decision(DecisionNode),
    /// The branch ends.
    Terminal(TerminalNode),
}

/// A betting tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTree {
    pub(crate) nodes: Vec<Node>,
    /// Position of each player.
    pub positions: Vec<Position>,
    /// Stacks at the start of the hand (before antes and blinds), by player.
    pub initial_stacks: Vec<u64>,
}

impl GameTree {
    /// The root node.
    pub const ROOT: NodeId = 0;

    /// Node by id.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    /// Number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True when the tree has no nodes (never the case for a built tree).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Number of decision nodes.
    pub fn decision_count(&self) -> usize {
        self.nodes
            .iter()
            .filter(|n| matches!(n, Node::Decision(_)))
            .count()
    }

    /// Number of leaves.
    pub fn terminal_count(&self) -> usize {
        self.nodes.len() - self.decision_count()
    }

    /// Follow `path` from the root and return the node it reaches, or `None` if some action is
    /// not offered where the path takes it.
    pub fn find(&self, path: &[Action]) -> Option<NodeId> {
        let mut id = Self::ROOT;
        for action in path {
            match self.nodes.get(id)? {
                Node::Decision(d) => id = d.edges.iter().find(|(a, _)| a == action)?.1,
                Node::Terminal(_) => return None,
            }
        }
        Some(id)
    }

    /// Verify the structural invariants: every decision has actions that lead to existing nodes,
    /// every node is reachable exactly once (a tree, not a graph), and each leaf's contributions
    /// add up to its pot with the rake no larger than the pot.
    pub fn check(&self) -> Result<()> {
        let bad = |m: String| Err(EngineError::internal(format!("tree invariant: {m}")));
        if self.nodes.is_empty() {
            return bad("empty tree".into());
        }
        let mut seen = vec![0u32; self.nodes.len()];
        seen[Self::ROOT] = 1;
        for (id, node) in self.nodes.iter().enumerate() {
            match node {
                Node::Decision(d) => {
                    if d.edges.is_empty() {
                        return bad(format!("decision {id} has no actions"));
                    }
                    for (_, child) in &d.edges {
                        match seen.get_mut(*child) {
                            Some(count) => *count += 1,
                            None => {
                                return bad(format!("node {id} points at missing node {child}"))
                            }
                        }
                    }
                }
                Node::Terminal(t) => {
                    let sum: u64 = t.contributions.iter().sum();
                    if sum != t.pot {
                        return bad(format!("leaf {id}: contributions {sum} != pot {}", t.pot));
                    }
                    if t.rake > t.pot {
                        return bad(format!("leaf {id}: rake {} exceeds pot {}", t.rake, t.pot));
                    }
                    if t.contributions.len() != self.positions.len()
                        || t.live.len() != self.positions.len()
                    {
                        return bad(format!("leaf {id}: per-player data has the wrong length"));
                    }
                }
            }
        }
        if let Some(id) = seen.iter().position(|&c| c != 1) {
            return bad(format!("node {id} is reached {} times", seen[id]));
        }
        Ok(())
    }
}
