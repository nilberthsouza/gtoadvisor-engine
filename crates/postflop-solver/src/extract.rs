//! The strategy, and optionally the value of each action, at any node reached by a path.

use crate::solver::{normalise, remove, times, CfrRun, Real};
use cards::{Card, CardSet, Combo};
use engine_core::{EngineError, Result};
use game_tree::{rename, PostflopNode, PostflopTree, Side, Step};
use poker_core::Action;

/// What happens at one decision, hand by hand.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeStrategy {
    /// Who acts.
    pub player: Side,
    /// Full board at the node.
    pub board: Vec<Card>,
    /// Offered actions, in tree order.
    pub actions: Vec<Action>,
    /// Probability of each action per hand, only for hands that fit the board.
    pub frequencies: Vec<(Combo, Vec<f64>)>,
    /// Expected chips of each action per hand, relative to the start of the spot and assuming
    /// average play afterwards. Present only when asked for; a hand that meets no opposing hand
    /// on this line is omitted.
    pub ev: Option<Vec<(Combo, Vec<f64>)>>,
}

impl<R: Real> CfrRun<R> {
    /// Follow `path` (actions and dealt cards) and report the decision it reaches.
    pub fn strategy_at(&self, path: &[Step], with_ev: bool) -> Result<NodeStrategy> {
        let bad = |m: &str| EngineError::invalid_request(format!("path: {m}"));
        let mut id = PostflopTree::ROOT;
        let mut board = 0;
        let mut real_board = self.tree.board().to_vec();
        // Renames real suits into those of the representative run-out being read.
        let mut naming = [0u8, 1, 2, 3];
        // Reach of each player along the path, in the representative naming.
        let mut reach = self.weights.clone();
        for step in path {
            match (self.tree.node(id), step) {
                (Some(PostflopNode::Decision(d)), Step::Action(action)) => {
                    let a =
                        d.edges.iter().position(|e| e.0 == *action).ok_or_else(|| {
                            bad("an action is not offered where the path takes it")
                        })?;
                    let p = d.player.index();
                    let n = self.hands[p].len();
                    let (block, here) = self.place(board, d.edges.len() * n);
                    let sigma = normalise(&self.strategy_sum[block][id][here], n);
                    reach[p] = times(&reach[p], &sigma[a * n..(a + 1) * n]);
                    id = d.edges[a].1;
                }
                (Some(PostflopNode::Chance { child, .. }), Step::Deal(card)) => {
                    let mut seen = CardSet::from_cards(&real_board)?;
                    if !seen.insert(*card) {
                        return Err(bad("the card is already on the board"));
                    }
                    real_board.push(*card);
                    let wanted = rename(*card, naming);
                    let (branch, permutation) = self.boards.list[board]
                        .branches
                        .iter()
                        .find_map(|b| {
                            b.members
                                .iter()
                                .find(|m| m.card == wanted)
                                .map(|m| (b, m.permutation))
                        })
                        .ok_or_else(|| bad("the card cannot be dealt here"))?;
                    // The reaches are symmetric, so removing the representative card is enough.
                    for (p, r) in reach.iter_mut().enumerate() {
                        *r = remove(r, &self.hands[p], branch.card);
                    }
                    let mut inverse = [0u8; 4];
                    for (from, &to) in permutation.iter().enumerate() {
                        inverse[usize::from(to)] = from as u8;
                    }
                    naming = naming.map(|s| inverse[usize::from(s)]);
                    board = branch.board;
                    id = *child;
                }
                _ => {
                    return Err(bad(
                        "a card is dealt where an action is due, or the reverse",
                    ))
                }
            }
        }
        let Some(PostflopNode::Decision(d)) = self.tree.node(id) else {
            return Err(bad("it does not end at a decision"));
        };
        let p = d.player.index();
        let n = self.hands[p].len();
        let (block, here) = self.place(board, d.edges.len() * n);
        let sigma = normalise(&self.strategy_sum[block][id][here], n);

        // Hand `h` in real suits plays as hand `i` in the representative ones.
        let dead = CardSet::from_cards(&real_board)?;
        let mut read = Vec::new();
        for (h, &combo) in self.hands[p].iter().enumerate() {
            if combo.conflicts_with(dead) {
                continue;
            }
            let renamed = Combo::new(rename(combo.high(), naming), rename(combo.low(), naming))?;
            let i = self.hands[p]
                .binary_search_by_key(&renamed.index(), |c| c.index())
                .map_err(|_| EngineError::internal("renamed hand is not in the range"))?;
            read.push((h, i));
        }
        let frequencies = read
            .iter()
            .map(|&(h, i)| {
                let probabilities = (0..d.edges.len()).map(|a| sigma[a * n + i]).collect();
                (self.hands[p][h], probabilities)
            })
            .collect();
        let ev = with_ev.then(|| {
            let opponent = &reach[1 - p];
            let compatible = self.compatible(p, opponent);
            let values: Vec<Vec<f64>> = d
                .edges
                .iter()
                .map(|&(_, child)| self.value(child, board, p, opponent, false))
                .collect();
            read.iter()
                .filter(|&&(_, i)| compatible[i] > 1e-12)
                .map(|&(h, i)| {
                    let per_action = values.iter().map(|v| v[i] / compatible[i]).collect();
                    (self.hands[p][h], per_action)
                })
                .collect()
        });
        Ok(NodeStrategy {
            player: d.player,
            board: real_board,
            actions: d.edges.iter().map(|e| e.0).collect(),
            frequencies,
            ev,
        })
    }
}
