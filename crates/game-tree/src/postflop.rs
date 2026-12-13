//! Heads-up postflop betting tree, flop to river.
//!
//! The betting structure does not depend on which card comes, so a turn or river is one
//! [`PostflopNode::Chance`] node with one child that stands for every card. The run-out is part of
//! the path instead ([`Step::Deal`]), so a node id plus the cards dealt identifies a spot. This
//! keeps the tree small; a solver still keeps separate strategies per run-out.

use betting_model::{legal_actions, BettingConfig, RakeConfig};
use cards::{Card, CardSet};
use engine_core::{EngineError, ErrorCode, Result};
use poker_core::{Action, BettingState, Phase, Position, Street};

use crate::NodeId;

/// One of the two players, by postflop acting order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Out of position: acts first on every street.
    Oop,
    /// In position.
    Ip,
}

impl Side {
    /// Index in per-player arrays: OOP 0, IP 1.
    pub const fn index(self) -> usize {
        match self {
            Side::Oop => 0,
            Side::Ip => 1,
        }
    }

    const fn from_index(i: usize) -> Side {
        if i == 0 {
            Side::Oop
        } else {
            Side::Ip
        }
    }
}

/// A player as the spot begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    /// Table position, for reporting. Who is in position comes from the field the seat is in.
    pub position: Position,
    /// Chips behind.
    pub stack: u64,
}

/// Betting offered on one street.
#[derive(Debug, Clone, PartialEq)]
pub struct StreetBetting {
    /// Sizes and limits of the out-of-position player. `max_aggressions` is the player's own cap:
    /// they may not bet or raise once the street already has that many.
    pub oop: BettingConfig,
    /// Sizes and limits of the in-position player.
    pub ip: BettingConfig,
    /// May OOP lead into the player who made the last bet or raise of the previous street?
    pub allow_donk: bool,
    /// Drop a size that is within this fraction of the next larger one (`0.1`: closer than 10%).
    /// `None` keeps every distinct size.
    pub merge_tolerance: Option<f64>,
    /// Also offer all-in when the player's stack is at most this many pots and a bet or raise is
    /// offered at all. `None` disables the rule.
    pub all_in_below_spr: Option<f64>,
}

impl StreetBetting {
    fn validate(&self) -> Result<()> {
        self.oop.validate()?;
        self.ip.validate()?;
        if self
            .merge_tolerance
            .is_some_and(|t| !(t.is_finite() && (0.0..1.0).contains(&t)))
        {
            return Err(EngineError::invalid_request(
                "merge_tolerance must be in [0, 1)",
            ));
        }
        if self
            .all_in_below_spr
            .is_some_and(|s| !(s.is_finite() && s > 0.0))
        {
            return Err(EngineError::invalid_request(
                "all_in_below_spr must be positive",
            ));
        }
        Ok(())
    }
}

/// Total of a bet or raise.
fn amount(action: Action) -> Option<u64> {
    match action {
        Action::Bet(to) | Action::Raise(to) => Some(to),
        _ => None,
    }
}

/// Apply the all-in and merging rules of a street to the offered actions, whose bets or raises
/// are in increasing order.
fn adjust_sizes(actions: &mut Vec<Action>, state: &BettingState, betting: &StreetBetting) {
    let player = &state.players()[state.to_act()];
    let max_to = player.street_commit + player.stack;
    let largest = actions.iter().rev().find_map(|&a| amount(a));
    let short = betting
        .all_in_below_spr
        .is_some_and(|spr| player.stack as f64 <= spr * state.pot() as f64);
    if short && largest.is_some_and(|to| to < max_to) {
        actions.push(if state.current_bet() == 0 {
            Action::Bet(max_to)
        } else {
            Action::Raise(max_to)
        });
    }
    let Some(tolerance) = betting.merge_tolerance else {
        return;
    };
    // From the largest down, so all-in and the larger of two close sizes survive.
    let mut kept: Option<u64> = None;
    for i in (0..actions.len()).rev() {
        let Some(to) = amount(actions[i]) else {
            continue;
        };
        match kept {
            Some(k) if (k - to) as f64 <= tolerance * k as f64 => {
                actions.remove(i);
            }
            _ => kept = Some(to),
        }
    }
}

/// Everything that defines a postflop tree. Nothing is defaulted.
#[derive(Debug, Clone, PartialEq)]
pub struct PostflopConfig {
    /// Street the spot starts on: flop, turn or river.
    pub street: Street,
    /// Board cards visible on that street (3, 4 or 5).
    pub board: Vec<Card>,
    /// Chips already in the pot.
    pub pot: u64,
    /// Big blind in chips (the smallest bet).
    pub big_blind: u64,
    /// The out-of-position player.
    pub oop: Seat,
    /// The in-position player.
    pub ip: Seat,
    /// Who made the last bet or raise before this spot; `None` if nobody holds the initiative.
    pub previous_aggressor: Option<Side>,
    /// One entry per street from `street` to the river.
    pub streets: Vec<StreetBetting>,
    /// Rake. A postflop spot has always seen the flop.
    pub rake: RakeConfig,
    /// Refuse to build a tree with more nodes than this (`UNSUPPORTED_CONFIGURATION`).
    pub max_nodes: usize,
}

/// A decision for one player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostflopDecision {
    /// Who acts.
    pub player: Side,
    /// Street of the decision.
    pub street: Street,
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
pub enum PostflopKind {
    /// The other player folded.
    Fold {
        /// Who takes the pot.
        winner: Side,
    },
    /// The hands are compared, after dealing any cards still to come (all-in before the river).
    Showdown,
}

/// A leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostflopTerminal {
    /// Why the branch ended.
    pub kind: PostflopKind,
    /// Street on which the betting ended.
    pub street: Street,
    /// Chips in the pot, the starting pot included and any uncalled bet returned.
    pub pot: u64,
    /// Rake taken from `pot`.
    pub rake: u64,
    /// Chips each player (OOP, IP) added to the pot since the spot began.
    pub contributions: [u64; 2],
}

impl PostflopTerminal {
    /// Net chips of OOP and IP relative to the start of the spot; the starting pot is there to be
    /// won. `showdown_winner` is the better hand, `None` for a tie (the pot is halved exactly);
    /// a fold leaf ignores it.
    pub fn payoffs(&self, showdown_winner: Option<Side>) -> [f64; 2] {
        let winner = match self.kind {
            PostflopKind::Fold { winner } => Some(winner),
            PostflopKind::Showdown => showdown_winner,
        };
        let prize = (self.pot - self.rake) as f64;
        let share = match winner {
            Some(Side::Oop) => [prize, 0.0],
            Some(Side::Ip) => [0.0, prize],
            None => [prize / 2.0, prize / 2.0],
        };
        [
            share[0] - self.contributions[0] as f64,
            share[1] - self.contributions[1] as f64,
        ]
    }
}

/// A node of a postflop tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostflopNode {
    /// A player decides.
    Decision(PostflopDecision),
    /// The next card is dealt.
    Chance {
        /// Street the card opens.
        street: Street,
        /// Betting that follows, the same for every card.
        child: NodeId,
    },
    /// The branch ends.
    Terminal(PostflopTerminal),
}

/// One step of a path: a player's action or the card dealt at a chance node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A bet, call, fold and so on.
    Action(Action),
    /// A turn or river card.
    Deal(Card),
}

/// A postflop betting tree. Node order is deterministic: depth-first, actions in the order
/// `betting_model::legal_actions` returns them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostflopTree {
    nodes: Vec<PostflopNode>,
    board: Vec<Card>,
}

impl PostflopTree {
    /// The root node.
    pub const ROOT: NodeId = 0;

    /// Node by id.
    pub fn node(&self, id: NodeId) -> Option<&PostflopNode> {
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

    /// Number of decision nodes, counting each betting template once whatever the run-out.
    pub fn decision_count(&self) -> usize {
        self.nodes
            .iter()
            .filter(|n| matches!(n, PostflopNode::Decision(_)))
            .count()
    }

    /// Board at the start of the spot.
    pub fn board(&self) -> &[Card] {
        &self.board
    }

    /// Follow `path` from the root. `None` if an action is not offered where the path takes it,
    /// a card is dealt where none is due (or the reverse), or the card is already on the board.
    pub fn find(&self, path: &[Step]) -> Option<NodeId> {
        let mut id = Self::ROOT;
        let mut seen = CardSet::from_cards(&self.board).ok()?;
        for step in path {
            id = match (self.nodes.get(id)?, step) {
                (PostflopNode::Decision(d), Step::Action(action)) => {
                    d.edges.iter().find(|(a, _)| a == action)?.1
                }
                (PostflopNode::Chance { child, .. }, Step::Deal(card)) => {
                    if !seen.insert(*card) {
                        return None;
                    }
                    *child
                }
                _ => return None,
            };
        }
        Some(id)
    }

    /// Verify the structure: every decision has actions, every node but the root is reached
    /// exactly once, every branch therefore ends in a leaf, and no leaf takes more rake than
    /// its pot.
    pub fn check(&self) -> Result<()> {
        let bad = |m: String| Err(EngineError::internal(format!("tree invariant: {m}")));
        if self.nodes.is_empty() {
            return bad("empty tree".into());
        }
        let mut seen = vec![0u32; self.nodes.len()];
        seen[Self::ROOT] = 1;
        for (id, node) in self.nodes.iter().enumerate() {
            let children: Vec<NodeId> = match node {
                PostflopNode::Decision(d) => {
                    if d.edges.is_empty() {
                        return bad(format!("decision {id} has no actions"));
                    }
                    d.edges.iter().map(|e| e.1).collect()
                }
                PostflopNode::Chance { child, .. } => vec![*child],
                PostflopNode::Terminal(t) => {
                    if t.rake > t.pot {
                        return bad(format!("leaf {id}: rake {} exceeds pot {}", t.rake, t.pot));
                    }
                    Vec::new()
                }
            };
            for child in children {
                // Children come after their parent, so there are no cycles.
                match seen.get_mut(child) {
                    Some(count) if child > id => *count += 1,
                    _ => return bad(format!("node {id} points at invalid node {child}")),
                }
            }
        }
        if let Some(id) = seen.iter().position(|&c| c != 1) {
            return bad(format!("node {id} is reached {} times", seen[id]));
        }
        Ok(())
    }
}

struct Builder<'a> {
    config: &'a PostflopConfig,
    nodes: Vec<PostflopNode>,
}

impl Builder<'_> {
    fn push(&mut self, node: PostflopNode) -> Result<NodeId> {
        if self.nodes.len() >= self.config.max_nodes {
            return Err(EngineError::new(
                ErrorCode::UnsupportedConfiguration,
                format!(
                    "the tree has more than {} nodes; reduce sizes or raises",
                    self.config.max_nodes
                ),
            ));
        }
        self.nodes.push(node);
        Ok(self.nodes.len() - 1)
    }

    fn terminal(&self, state: &BettingState) -> PostflopTerminal {
        let c = self.config;
        let stacks = [c.oop.stack, c.ip.stack];
        let mut contributions = [0u64; 2];
        for (i, p) in state.players().iter().enumerate().take(2) {
            contributions[i] = stacks[i] - p.stack;
        }
        let kind = match state.phase() {
            Phase::Complete(winner) => {
                // The state machine leaves the uncalled part of the last bet in the pot after a
                // fold. It goes back to the bettor, so no rake is taken on it.
                let loser = 1 - winner;
                contributions[winner] = contributions[winner].min(contributions[loser]);
                PostflopKind::Fold {
                    winner: Side::from_index(winner),
                }
            }
            _ => PostflopKind::Showdown,
        };
        let pot = c.pot + contributions[0] + contributions[1];
        PostflopTerminal {
            kind,
            street: state.street(),
            pot,
            rake: c.rake.rake(pot, true),
            contributions,
        }
    }

    /// Any card that is not on the state's board. Betting does not depend on the card, but the
    /// rules engine needs one to open the next street.
    fn placeholder(state: &BettingState) -> Result<Card> {
        Card::all()
            .find(|c| !state.board().contains(c))
            .ok_or_else(|| EngineError::internal("no card left to deal"))
    }

    /// Build the subtree for `state` and return its root id. `aggressor` made the last bet or
    /// raise of this street, `initiative` that of the previous one.
    fn build(
        &mut self,
        state: &BettingState,
        initiative: Option<Side>,
        aggressor: Option<Side>,
    ) -> Result<NodeId> {
        match state.phase() {
            Phase::Betting => self.decision(state, initiative, aggressor),
            Phase::AwaitingBoard(street) => {
                let can_bet = state.players().iter().filter(|p| p.is_active()).count();
                if can_bet < 2 {
                    let leaf = self.terminal(state);
                    return self.push(PostflopNode::Terminal(leaf));
                }
                let id = self.push(PostflopNode::Chance { street, child: 0 })?;
                let mut next = state.clone();
                next.deal(&[Self::placeholder(state)?])?;
                let built = self.build(&next, aggressor, None)?;
                if let PostflopNode::Chance { child, .. } = &mut self.nodes[id] {
                    *child = built;
                }
                Ok(id)
            }
            Phase::Showdown | Phase::Complete(_) => {
                let leaf = self.terminal(state);
                self.push(PostflopNode::Terminal(leaf))
            }
        }
    }

    fn decision(
        &mut self,
        state: &BettingState,
        initiative: Option<Side>,
        aggressor: Option<Side>,
    ) -> Result<NodeId> {
        let config = self.config;
        let index = state.to_act();
        let player = Side::from_index(index);
        let street = state.street();
        let betting = &config.streets[street.board_len() - config.street.board_len()];
        let mut actions = match player {
            Side::Oop => legal_actions(state, &betting.oop)?,
            Side::Ip => legal_actions(state, &betting.ip)?,
        };
        if player == Side::Oop && !betting.allow_donk && initiative == Some(Side::Ip) {
            actions.retain(|a| !matches!(a, Action::Bet(_)));
        }
        adjust_sizes(&mut actions, state, betting);
        let id = self.push(PostflopNode::Decision(PostflopDecision {
            player,
            street,
            pot: state.pot(),
            to_call: state.to_call(),
            stack: state.players()[index].stack,
            edges: Vec::new(),
        }))?;
        let mut edges = Vec::with_capacity(actions.len());
        for action in actions {
            let mut next = state.clone();
            next.apply(action)?;
            let aggressor = match action {
                Action::Bet(_) | Action::Raise(_) => Some(player),
                _ => aggressor,
            };
            edges.push((action, self.build(&next, initiative, aggressor)?));
        }
        if let PostflopNode::Decision(d) = &mut self.nodes[id] {
            d.edges = edges;
        }
        Ok(id)
    }
}

/// Build the betting tree of a heads-up postflop spot.
///
/// A called all-in before the river ends in a showdown leaf: no chance nodes follow, because
/// nobody has a decision left. The tree is fully determined by the configuration.
pub fn build_postflop_tree(config: &PostflopConfig) -> Result<PostflopTree> {
    if config.street == Street::Preflop {
        return Err(EngineError::invalid_request(
            "a postflop tree starts on the flop, turn or river",
        ));
    }
    let wanted = 6 - config.street.board_len();
    if config.streets.len() != wanted {
        return Err(EngineError::invalid_request(format!(
            "{:?} needs betting for {wanted} streets, got {}",
            config.street,
            config.streets.len()
        )));
    }
    for street in &config.streets {
        street.validate()?;
    }
    config.rake.validate()?;
    if config.pot == 0 {
        return Err(EngineError::invalid_request("the pot must be positive"));
    }
    let root = BettingState::new_postflop(
        config.street,
        &config.board,
        config.pot,
        &[
            (config.oop.position, config.oop.stack),
            (config.ip.position, config.ip.stack),
        ],
        config.big_blind,
    )?;
    let mut builder = Builder {
        config,
        nodes: Vec::new(),
    };
    builder.build(&root, config.previous_aggressor, None)?;
    let tree = PostflopTree {
        nodes: builder.nodes,
        board: config.board.clone(),
    };
    tree.check()?;
    Ok(tree)
}
