use crate::tree::{DecisionNode, GameTree, Node, NodeId, TerminalKind, TerminalNode};
use betting_model::{legal_actions, BettingConfig, RakeConfig};
use engine_core::{EngineError, ErrorCode, Result};
use poker_core::{BettingState, Phase};

/// Everything that defines a preflop tree. Nothing is defaulted.
#[derive(Debug, Clone, PartialEq)]
pub struct PreflopConfig {
    /// Starting stacks in chips, in preflop acting order (`poker_core::positions_for`).
    pub stacks: Vec<u64>,
    /// Small blind in chips.
    pub small_blind: u64,
    /// Big blind in chips.
    pub big_blind: u64,
    /// Ante every player posts (0 for none).
    pub ante: u64,
    /// Bet sizing and limits.
    pub betting: BettingConfig,
    /// Rake.
    pub rake: RakeConfig,
    /// Refuse to build a tree with more nodes than this (`UNSUPPORTED_CONFIGURATION`).
    pub max_nodes: usize,
}

struct Builder<'a> {
    config: &'a PreflopConfig,
    nodes: Vec<Node>,
}

impl Builder<'_> {
    fn push(&mut self, node: Node) -> Result<NodeId> {
        if self.nodes.len() >= self.config.max_nodes {
            return Err(EngineError::new(
                ErrorCode::UnsupportedConfiguration,
                format!(
                    "the tree has more than {} nodes; reduce sizes, raises or players",
                    self.config.max_nodes
                ),
            ));
        }
        self.nodes.push(node);
        Ok(self.nodes.len() - 1)
    }

    fn terminal(&self, state: &BettingState) -> TerminalNode {
        let c = self.config;
        let mut contributions: Vec<u64> = c
            .stacks
            .iter()
            .zip(state.players())
            .map(|(&s, p)| s - p.stack)
            .collect();
        let live: Vec<bool> = state.players().iter().map(|p| !p.folded).collect();
        if let Phase::Complete(winner) = state.phase() {
            // The uncalled part of the last bet (or blind) goes back before any rake.
            let matched = contributions
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != winner)
                .map(|(_, &chips)| chips)
                .max()
                .unwrap_or(0);
            contributions[winner] = contributions[winner].min(matched);
        }
        let pot = contributions.iter().sum();
        let (kind, saw_flop) = match state.phase() {
            Phase::Complete(winner) => (TerminalKind::Fold { winner }, false),
            _ => {
                let can_bet = state.players().iter().filter(|p| p.is_active()).count();
                let kind = if can_bet >= 2 {
                    TerminalKind::Flop
                } else {
                    TerminalKind::AllInShowdown
                };
                (kind, true)
            }
        };
        TerminalNode {
            kind,
            pot,
            rake: c.rake.rake(pot, saw_flop),
            contributions,
            live,
        }
    }

    /// Build the subtree for `state` and return its root id. The node is pushed before its
    /// children so ids follow depth-first order.
    fn build(&mut self, state: &BettingState) -> Result<NodeId> {
        if state.phase() != Phase::Betting {
            let leaf = self.terminal(state);
            return self.push(Node::Terminal(leaf));
        }
        let actions = legal_actions(state, &self.config.betting)?;
        let player = state.to_act();
        let id = self.push(Node::Decision(DecisionNode {
            player,
            pot: state.pot(),
            to_call: state.to_call(),
            stack: state.players()[player].stack,
            edges: Vec::new(),
        }))?;
        let mut edges = Vec::with_capacity(actions.len());
        for action in actions {
            let mut next = state.clone();
            next.apply(action)?;
            edges.push((action, self.build(&next)?));
        }
        if let Node::Decision(d) = &mut self.nodes[id] {
            d.edges = edges;
        }
        Ok(id)
    }
}

/// Build the full preflop betting tree for `config`.
///
/// Leaves are folds, all-in showdowns and "continue on the flop". The tree is fully determined by
/// the configuration; calling this twice gives equal trees.
pub fn build_preflop_tree(config: &PreflopConfig) -> Result<GameTree> {
    config.betting.validate()?;
    config.rake.validate()?;
    let root = BettingState::new_preflop_with_ante(
        &config.stacks,
        config.small_blind,
        config.big_blind,
        config.ante,
    )?;
    let positions = root.players().iter().map(|p| p.position).collect();
    let mut builder = Builder {
        config,
        nodes: Vec::new(),
    };
    builder.build(&root)?;
    let tree = GameTree {
        nodes: builder.nodes,
        positions,
        initial_stacks: config.stacks.clone(),
    };
    tree.check()?;
    Ok(tree)
}
