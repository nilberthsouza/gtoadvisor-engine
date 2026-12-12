//! Vectorised CFR on a heads-up preflop betting tree.
//!
//! Every tree node holds one value per hand class (169), so one pass over the tree updates all
//! classes at once. Hidden information is only the class, so a class's decision at a node is its
//! information set, and a best response can pick the best action class by class.
//!
//! Leaves: a fold pays a fixed amount; a showdown or a flop leaf pays `pot * equity - contribution`
//! (equity realisation with `R = 1`, see `docs/PREFLOP_SOLVER.md`). Rake and three or more players
//! are refused, as the game is then not zero-sum or has no equilibrium guarantee.

use crate::matchups::{EquityMatrix, Matchups};
use cards::NUM_CLASSES;
use cfr::Variant;
use engine_core::{EngineError, ErrorCode, Result};
use game_tree::{GameTree, Node, NodeId, TerminalKind, TerminalNode};
use std::ops::ControlFlow;

const N: usize = NUM_CLASSES;

/// Per class and per action probabilities at every decision node.
#[derive(Debug, Clone, PartialEq)]
pub struct PreflopStrategy {
    nodes: Vec<Vec<Vec<f64>>>,
}

impl PreflopStrategy {
    /// Probability that `class` takes edge `action` at `node` (0 for anything unknown).
    pub fn probability(&self, node: NodeId, action: usize, class: usize) -> f64 {
        self.nodes
            .get(node)
            .and_then(|actions| actions.get(action))
            .and_then(|classes| classes.get(class))
            .copied()
            .unwrap_or(0.0)
    }

    /// Number of actions at `node` (0 for a leaf).
    pub fn actions(&self, node: NodeId) -> usize {
        self.nodes.get(node).map_or(0, Vec::len)
    }
}

/// Value and exploitability of a strategy pair, in chips.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// Expected payoff of each player when both follow the average strategy.
    pub value: [f64; 2],
    /// Expected payoff of each player when it best-responds to the other's average strategy.
    pub best_response: [f64; 2],
    /// `((br0 - v0) + (br1 - v1)) / 2`: zero at equilibrium, never negative.
    pub exploitability: f64,
    /// Pot at the first decision, the reference for "% of pot".
    pub root_pot: u64,
}

impl Evaluation {
    /// Exploitability as a percentage of the pot at the first decision.
    pub fn exploitability_pct_of_pot(&self) -> f64 {
        if self.root_pot == 0 {
            0.0
        } else {
            100.0 * self.exploitability / self.root_pot as f64
        }
    }
}

/// A CFR run on one tree and one pair of ranges.
pub struct PreflopSolver<'a> {
    tree: &'a GameTree,
    variant: Variant,
    weights: [Vec<f64>; 2],
    /// Ordered deal counts, `counts[i * N + j]`.
    counts: Vec<f64>,
    /// Deal counts times the equity of `i` against `j`.
    counts_equity: Vec<f64>,
    total: f64,
    regrets: Vec<Vec<Vec<f64>>>,
    strategy_sum: Vec<Vec<Vec<f64>>>,
    iterations: u64,
}

fn unsupported(message: &str) -> EngineError {
    EngineError::new(ErrorCode::UnsupportedConfiguration, message)
}

/// Normalise per class across actions; uniform when a class has nothing positive.
fn columns_to_probs(rows: &[Vec<f64>], floor_at_zero: bool) -> Vec<Vec<f64>> {
    let mut totals = vec![0.0; N];
    for row in rows {
        for (t, x) in totals.iter_mut().zip(row) {
            *t += if floor_at_zero { x.max(0.0) } else { *x };
        }
    }
    let uniform = 1.0 / rows.len().max(1) as f64;
    rows.iter()
        .map(|row| {
            row.iter()
                .zip(&totals)
                .map(|(x, t)| {
                    if *t > 0.0 {
                        (if floor_at_zero { x.max(0.0) } else { *x }) / t
                    } else {
                        uniform
                    }
                })
                .collect()
        })
        .collect()
}

fn scale(reach: &[f64], by: &[f64]) -> Vec<f64> {
    reach.iter().zip(by).map(|(r, s)| r * s).collect()
}

impl<'a> PreflopSolver<'a> {
    /// Prepare a run. `ranges` hold a weight in `[0, 1]` for each of the 169 classes, per player
    /// in tree order. Fails for rake, for other than two players, and for unusable ranges.
    pub fn new(
        tree: &'a GameTree,
        ranges: [Vec<f64>; 2],
        matchups: &Matchups,
        equity: &EquityMatrix,
        variant: Variant,
    ) -> Result<Self> {
        if tree.positions.len() != 2 {
            return Err(unsupported(
                "only heads-up preflop can be solved (issue 56 tracks more players)",
            ));
        }
        for range in &ranges {
            if range.len() != N
                || range
                    .iter()
                    .any(|w| !w.is_finite() || !(0.0..=1.0).contains(w))
            {
                return Err(EngineError::invalid_request(format!(
                    "a range needs {N} weights between 0 and 1"
                )));
            }
        }
        let mut regrets = Vec::with_capacity(tree.len());
        for id in 0..tree.len() {
            match tree.node(id) {
                Some(Node::Decision(d)) => {
                    if d.player > 1 {
                        return Err(EngineError::internal("decision for an unknown player"));
                    }
                    regrets.push(vec![vec![0.0; N]; d.edges.len()]);
                }
                Some(Node::Terminal(t)) => {
                    if t.rake > 0 {
                        return Err(unsupported(
                            "rake makes the game general-sum and is not solved yet (issue 55)",
                        ));
                    }
                    regrets.push(Vec::new());
                }
                None => return Err(EngineError::internal("missing tree node")),
            }
        }
        let mut counts = vec![0.0; N * N];
        let mut counts_equity = vec![0.0; N * N];
        for i in 0..N {
            for j in 0..N {
                let n = f64::from(matchups.count(i, j));
                counts[i * N + j] = n;
                counts_equity[i * N + j] = n * equity.get(i, j);
            }
        }
        let total: f64 = (0..N)
            .map(|i| {
                (0..N)
                    .map(|j| ranges[0][i] * ranges[1][j] * counts[i * N + j])
                    .sum::<f64>()
            })
            .sum();
        if total <= 0.0 {
            return Err(EngineError::invalid_request(
                "the two ranges can never be dealt together",
            ));
        }
        Ok(Self {
            tree,
            variant,
            weights: ranges,
            counts,
            counts_equity,
            total,
            strategy_sum: regrets.clone(),
            regrets,
            iterations: 0,
        })
    }

    /// Iterations completed.
    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    /// One iteration: a pass updating player 0, then one updating player 1.
    pub fn iterate(&mut self) {
        self.iterations += 1;
        let own = vec![1.0; N];
        for u in 0..2 {
            let opponent = self.weights[1 - u].clone();
            self.update(GameTree::ROOT, u, &opponent, &own);
        }
        if let Some((positive, negative)) = self.variant.regret_discount(self.iterations) {
            for node in &mut self.regrets {
                for row in node {
                    for r in row {
                        *r *= if *r > 0.0 { positive } else { negative };
                    }
                }
            }
        }
    }

    /// Run `count` more iterations.
    pub fn run(&mut self, count: u64) {
        for _ in 0..count {
            self.iterate();
        }
    }

    /// Run up to `count` iterations, calling `hook` with the number completed so far after each
    /// one. The hook may return `ControlFlow::Break(())` to stop early (cancellation, a time
    /// limit, a checkpoint written elsewhere). Returns the iterations actually run.
    pub fn run_with<F>(&mut self, count: u64, mut hook: F) -> u64
    where
        F: FnMut(u64) -> ControlFlow<()>,
    {
        let mut done = 0;
        while done < count {
            self.iterate();
            done += 1;
            if hook(self.iterations).is_break() {
                break;
            }
        }
        done
    }

    /// The average strategy, the one that converges.
    pub fn average_strategy(&self) -> PreflopStrategy {
        PreflopStrategy {
            nodes: self
                .strategy_sum
                .iter()
                .map(|rows| {
                    if rows.is_empty() {
                        Vec::new()
                    } else {
                        columns_to_probs(rows, false)
                    }
                })
                .collect(),
        }
    }

    /// Value and exploitability of the current average strategy.
    pub fn evaluation(&self) -> Evaluation {
        let strategy = self.average_strategy();
        let per_player: Vec<(f64, f64)> = (0..2)
            .map(|u| {
                let opponent = &self.weights[1 - u];
                let mine = self.value(GameTree::ROOT, u, opponent, &strategy, false);
                let best = self.value(GameTree::ROOT, u, opponent, &strategy, true);
                (self.weighted(u, &mine), self.weighted(u, &best))
            })
            .collect();
        let value = [per_player[0].0, per_player[1].0];
        let best_response = [per_player[0].1, per_player[1].1];
        let root_pot = match self.tree.node(GameTree::ROOT) {
            Some(Node::Decision(d)) => d.pot,
            _ => 0,
        };
        Evaluation {
            value,
            best_response,
            exploitability: ((best_response[0] - value[0]) + (best_response[1] - value[1])) / 2.0,
            root_pot,
        }
    }

    /// Sum of a per-class value vector over the player's range, as chips per deal.
    fn weighted(&self, player: usize, values: &[f64]) -> f64 {
        self.weights[player]
            .iter()
            .zip(values)
            .map(|(w, v)| w * v)
            .sum::<f64>()
            / self.total
    }

    /// Counterfactual value of every class of `player` at a leaf, with the opponent's reach
    /// (range weight times its own earlier choices) in `reach_opp`.
    fn terminal(&self, t: &TerminalNode, player: usize, reach_opp: &[f64]) -> Vec<f64> {
        let fixed = match t.kind {
            TerminalKind::Fold { .. } => Some(
                t.fold_payoffs()
                    .and_then(|p| p.get(player).copied())
                    .unwrap_or(0) as f64,
            ),
            _ => None,
        };
        let pot = t.pot as f64;
        let contribution = t.contributions.get(player).copied().unwrap_or(0) as f64;
        (0..N)
            .map(|i| {
                let row = i * N..(i + 1) * N;
                let dot = |m: &[f64]| -> f64 { m.iter().zip(reach_opp).map(|(a, b)| a * b).sum() };
                let deals = dot(&self.counts[row.clone()]);
                match fixed {
                    Some(f) => f * deals,
                    None => pot * dot(&self.counts_equity[row]) - contribution * deals,
                }
            })
            .collect()
    }

    /// Training pass for `update`: returns its counterfactual values and adjusts regrets.
    fn update(
        &mut self,
        id: NodeId,
        update: usize,
        reach_opp: &[f64],
        reach_own: &[f64],
    ) -> Vec<f64> {
        let tree = self.tree;
        let decision = match tree.node(id) {
            Some(Node::Terminal(t)) => return self.terminal(t, update, reach_opp),
            Some(Node::Decision(d)) => d,
            None => return vec![0.0; N],
        };
        let sigma = columns_to_probs(&self.regrets[id], true);
        if decision.player != update {
            let mut node = vec![0.0; N];
            for (a, (_, child)) in decision.edges.iter().enumerate() {
                let v = self.update(*child, update, &scale(reach_opp, &sigma[a]), reach_own);
                for (n, x) in node.iter_mut().zip(&v) {
                    *n += x;
                }
            }
            return node;
        }
        let mut child_values = Vec::with_capacity(decision.edges.len());
        for (a, (_, child)) in decision.edges.iter().enumerate() {
            child_values.push(self.update(*child, update, reach_opp, &scale(reach_own, &sigma[a])));
        }
        let mut node = vec![0.0; N];
        for (v, s) in child_values.iter().zip(&sigma) {
            for ((n, x), p) in node.iter_mut().zip(v).zip(s) {
                *n += x * p;
            }
        }
        let floor = self.variant.floors_regrets();
        let weight = self.variant.average_weight(self.iterations);
        for (a, v) in child_values.iter().enumerate() {
            for ((r, x), n) in self.regrets[id][a].iter_mut().zip(v).zip(&node) {
                *r += x - n;
                if floor && *r < 0.0 {
                    *r = 0.0;
                }
            }
            for ((s, own), p) in self.strategy_sum[id][a]
                .iter_mut()
                .zip(reach_own)
                .zip(&sigma[a])
            {
                *s += weight * own * p;
            }
        }
        node
    }

    /// Value of `player`'s classes under `strategy`, or against it with a best response.
    fn value(
        &self,
        id: NodeId,
        player: usize,
        reach_opp: &[f64],
        strategy: &PreflopStrategy,
        best_response: bool,
    ) -> Vec<f64> {
        let decision = match self.tree.node(id) {
            Some(Node::Terminal(t)) => return self.terminal(t, player, reach_opp),
            Some(Node::Decision(d)) => d,
            None => return vec![0.0; N],
        };
        let sigma = &strategy.nodes[id];
        if decision.player != player {
            let mut node = vec![0.0; N];
            for (a, (_, child)) in decision.edges.iter().enumerate() {
                let reach = scale(reach_opp, &sigma[a]);
                let v = self.value(*child, player, &reach, strategy, best_response);
                for (n, x) in node.iter_mut().zip(&v) {
                    *n += x;
                }
            }
            return node;
        }
        let values: Vec<Vec<f64>> = decision
            .edges
            .iter()
            .map(|(_, child)| self.value(*child, player, reach_opp, strategy, best_response))
            .collect();
        if best_response {
            let mut best = values[0].clone();
            for v in &values[1..] {
                for (b, x) in best.iter_mut().zip(v) {
                    if *x > *b {
                        *b = *x;
                    }
                }
            }
            best
        } else {
            let mut node = vec![0.0; N];
            for (v, s) in values.iter().zip(sigma) {
                for ((n, x), p) in node.iter_mut().zip(v).zip(s) {
                    *n += x * p;
                }
            }
            node
        }
    }
}
