//! Vectorised CFR, values and best response.

use crate::boards::Boards;
use cards::{Card, Combo};
use cfr::Variant;
use engine_core::{EngineError, Result};
use game_tree::{
    Isomorphism, NodeId, PostflopKind, PostflopNode, PostflopTerminal, PostflopTree, Side,
    SpotRanges,
};
use std::ops::ControlFlow;

/// Value and exploitability of the average strategies, in chips relative to the start of the spot.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    /// Expected payoff of OOP and IP when both follow their average strategy.
    pub value: [f64; 2],
    /// Expected payoff of each when it best-responds to the other.
    pub best_response: [f64; 2],
    /// `((br0 - v0) + (br1 - v1)) / 2`: zero at equilibrium, never negative.
    pub exploitability: f64,
    /// Pot at the start of the spot, the reference for "% of pot".
    pub pot: u64,
}

impl Evaluation {
    /// Exploitability as a percentage of the starting pot.
    pub fn exploitability_pct_of_pot(&self) -> f64 {
        100.0 * self.exploitability / self.pot.max(1) as f64
    }
}

/// How regrets and strategy sums are stored. Arithmetic is always `f64`.
pub trait Real: Copy + Default {
    /// Round to storage precision.
    fn of(value: f64) -> Self;
    /// Read back.
    fn get(self) -> f64;
}

impl Real for f32 {
    fn of(value: f64) -> Self {
        value as f32
    }
    fn get(self) -> f64 {
        f64::from(self)
    }
}

impl Real for f64 {
    fn of(value: f64) -> Self {
        value
    }
    fn get(self) -> f64 {
        self
    }
}

/// The solver as used: `f32` storage.
pub type PostflopSolver = CfrRun<f32>;

/// The same with `f64` storage, to measure what `f32` costs. Twice the memory.
pub type PreciseSolver = CfrRun<f64>;

/// Stored values, indexed `[block][node]`, each holding `boards * actions * hands`.
pub(crate) type Store<R> = Vec<Vec<Vec<R>>>;

/// A CFR run on one tree and one pair of ranges. Single-threaded and fully deterministic.
pub struct CfrRun<R: Real> {
    pub(crate) tree: PostflopTree,
    pub(crate) hands: [Vec<Combo>; 2],
    pub(crate) weights: [Vec<f64>; 2],
    /// `same[p][h]`: the index of hand `h` of player `p` in the other range, if it is there.
    same: [Vec<Option<usize>>; 2],
    pub(crate) boards: Boards,
    regrets: Store<R>,
    pub(crate) strategy_sum: Store<R>,
    total: f64,
    pot: u64,
    variant: Variant,
    iterations: u64,
}

/// Regret matching, or normalisation of strategy sums: per hand over the actions, uniform when a
/// hand has nothing positive. The block and the result are indexed `action * hands + hand`.
pub(crate) fn normalise<R: Real>(block: &[R], hands: usize) -> Vec<f64> {
    let hands = hands.max(1);
    let actions = block.len() / hands;
    let mut totals = vec![0.0; hands];
    for row in block.chunks_exact(hands) {
        for (t, &x) in totals.iter_mut().zip(row) {
            *t += x.get().max(0.0);
        }
    }
    let uniform = 1.0 / actions.max(1) as f64;
    block
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let total = totals[i % hands];
            if total > 0.0 {
                x.get().max(0.0) / total
            } else {
                uniform
            }
        })
        .collect()
}

pub(crate) fn times(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(x, y)| x * y).collect()
}

fn blocked(combo: Combo, card: Card) -> bool {
    combo.high() == card || combo.low() == card
}

/// Zero the hands that hold `card`.
pub(crate) fn remove(reach: &[f64], hands: &[Combo], card: Card) -> Vec<f64> {
    reach
        .iter()
        .zip(hands)
        .map(|(&r, &h)| if blocked(h, card) { 0.0 } else { r })
        .collect()
}

impl<R: Real> CfrRun<R> {
    /// Allocate a run. Check the size with `game_tree::estimate` first: this allocates it all.
    pub fn new(tree: PostflopTree, ranges: &SpotRanges, variant: Variant) -> Result<Self> {
        let oop = ranges.reach(Side::Oop);
        let ip = ranges.reach(Side::Ip);
        let hands: [Vec<Combo>; 2] = [
            oop.iter().map(|x| x.0).collect(),
            ip.iter().map(|x| x.0).collect(),
        ];
        let weights: [Vec<f64>; 2] = [
            oop.iter().map(|x| x.1).collect(),
            ip.iter().map(|x| x.1).collect(),
        ];
        // Hands are in combo index order, so they can be searched.
        let same = [0, 1].map(|p: usize| {
            hands[p]
                .iter()
                .map(|c| {
                    hands[1 - p]
                        .binary_search_by_key(&c.index(), |o| o.index())
                        .ok()
                })
                .collect()
        });
        let total = ranges.compatible_weight();
        if total <= 0.0 {
            return Err(EngineError::invalid_request(
                "the two ranges can never be dealt together",
            ));
        }
        let iso = Isomorphism::new(ranges.range(Side::Oop), ranges.range(Side::Ip));
        let boards = Boards::build(tree.board(), &iso, &hands)?;
        let start = tree.board().len();
        let mut regrets: Store<R> = vec![Vec::with_capacity(tree.len()); boards.per_block.len()];
        let mut pot = 0;
        for id in 0..tree.len() {
            let (depth, width) = match tree.node(id) {
                Some(PostflopNode::Decision(d)) => {
                    if id == PostflopTree::ROOT {
                        pot = d.pot;
                    }
                    let width = d.edges.len() * hands[d.player.index()].len();
                    (d.street.board_len() - start, width)
                }
                Some(_) => (0, 0),
                None => return Err(EngineError::internal("missing tree node")),
            };
            for (block, counts) in regrets.iter_mut().zip(&boards.per_block) {
                block.push(vec![R::default(); counts[depth] * width]);
            }
        }
        Ok(CfrRun {
            strategy_sum: regrets.clone(),
            regrets,
            tree,
            hands,
            weights,
            same,
            boards,
            total,
            pot,
            variant,
            iterations: 0,
        })
    }

    /// Iterations completed.
    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    /// Bytes held by regrets and strategy sums.
    pub fn memory_bytes(&self) -> u64 {
        let values: usize = self.regrets.iter().flatten().map(Vec::len).sum();
        (2 * values * std::mem::size_of::<R>()) as u64
    }

    /// Where the values of one node on one board live: block, and range inside the node.
    pub(crate) fn place(&self, board: usize, size: usize) -> (usize, std::ops::Range<usize>) {
        let board = &self.boards.list[board];
        let start = board.slot * size;
        (board.block, start..start + size)
    }

    /// Number of boards solved on the starting street and on each later one.
    pub fn boards_per_street(&self) -> Vec<u64> {
        let cards = self.tree.board().len();
        (cards..=5)
            .map(|n| {
                self.boards
                    .list
                    .iter()
                    .filter(|b| b.cards.len() == n)
                    .count() as u64
            })
            .collect()
    }

    /// The tree being solved.
    pub fn tree(&self) -> &PostflopTree {
        &self.tree
    }

    /// One iteration: a pass updating OOP, then one updating IP.
    pub fn iterate(&mut self) {
        self.iterations += 1;
        for player in 0..2 {
            let opponent = self.weights[1 - player].clone();
            let own = vec![1.0; self.hands[player].len()];
            self.update(PostflopTree::ROOT, 0, player, &opponent, &own);
        }
        if let Some((positive, negative)) = self.variant.regret_discount(self.iterations) {
            for node in self.regrets.iter_mut().flatten() {
                for r in node {
                    let value = r.get();
                    *r = R::of(value * if value > 0.0 { positive } else { negative });
                }
            }
        }
    }

    /// Run up to `count` iterations, calling `hook` with the number completed after each one. The
    /// hook stops the run with `ControlFlow::Break(())`. Returns the iterations run here.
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

    /// Run `count` more iterations.
    pub fn run(&mut self, count: u64) {
        self.run_with(count, |_| ControlFlow::Continue(()));
    }

    /// Value and exploitability of the current average strategy.
    pub fn evaluation(&self) -> Evaluation {
        let mut value = [0.0; 2];
        let mut best_response = [0.0; 2];
        for player in 0..2 {
            let opponent = &self.weights[1 - player];
            for (best, out) in [(false, &mut value), (true, &mut best_response)] {
                let v = self.value(PostflopTree::ROOT, 0, player, opponent, best);
                out[player] = self.weights[player]
                    .iter()
                    .zip(&v)
                    .map(|(w, v)| w * v)
                    .sum::<f64>()
                    / self.total;
            }
        }
        Evaluation {
            value,
            best_response,
            exploitability: ((best_response[0] - value[0]) + (best_response[1] - value[1])) / 2.0,
            pot: self.pot,
        }
    }

    /// Opponent reach that does not share a card with each hand of `player`.
    pub(crate) fn compatible(&self, player: usize, reach_opp: &[f64]) -> Vec<f64> {
        let opponent = &self.hands[1 - player];
        let mut by_card = [0.0f64; 52];
        let mut total = 0.0;
        for (&r, c) in reach_opp.iter().zip(opponent) {
            total += r;
            by_card[usize::from(c.high().id())] += r;
            by_card[usize::from(c.low().id())] += r;
        }
        self.hands[player]
            .iter()
            .zip(&self.same[player])
            .map(|(c, same)| {
                // Inclusion-exclusion: the identical hand was subtracted twice.
                total - by_card[usize::from(c.high().id())] - by_card[usize::from(c.low().id())]
                    + same.map_or(0.0, |i| reach_opp[i])
            })
            .collect()
    }

    /// Showdown on a river board: sweep both ranges from weakest to strongest and back.
    fn sweep(
        &self,
        terminal: &PostflopTerminal,
        board: usize,
        player: usize,
        reach_opp: &[f64],
    ) -> Vec<f64> {
        let if_oop = terminal.payoffs(Some(Side::Oop))[player];
        let if_ip = terminal.payoffs(Some(Side::Ip))[player];
        let (win, lose) = if player == 0 {
            (if_oop, if_ip)
        } else {
            (if_ip, if_oop)
        };
        let tie = terminal.payoffs(None)[player];
        let mine = &self.boards.list[board].order[player];
        let theirs = &self.boards.list[board].order[1 - player];
        let hands = &self.hands[player];
        let opponent = &self.hands[1 - player];
        let mut out: Vec<f64> = self
            .compatible(player, reach_opp)
            .iter()
            .map(|c| tie * c)
            .collect();
        // The ascending pass collects weaker hands (a win), the descending one stronger hands.
        for (descending, gain) in [(false, win - tie), (true, lose - tie)] {
            let at = |list: &[(u32, usize)], k: usize| {
                if descending {
                    list[list.len() - 1 - k]
                } else {
                    list[k]
                }
            };
            let mut by_card = [0.0f64; 52];
            let mut total = 0.0;
            let mut next = 0;
            for k in 0..mine.len() {
                let (strength, h) = at(mine, k);
                while next < theirs.len() {
                    let (other, o) = at(theirs, next);
                    let beyond = if descending {
                        other <= strength
                    } else {
                        other >= strength
                    };
                    if beyond {
                        break;
                    }
                    let r = reach_opp[o];
                    total += r;
                    by_card[usize::from(opponent[o].high().id())] += r;
                    by_card[usize::from(opponent[o].low().id())] += r;
                    next += 1;
                }
                let c = hands[h];
                // The identical hand has equal strength, so it was never collected.
                out[h] += gain
                    * (total
                        - by_card[usize::from(c.high().id())]
                        - by_card[usize::from(c.low().id())]);
            }
        }
        out
    }

    /// Value of a leaf for each hand of `player`, dealing any cards still to come.
    fn leaf(
        &self,
        terminal: &PostflopTerminal,
        board: usize,
        player: usize,
        reach_opp: &[f64],
    ) -> Vec<f64> {
        if let PostflopKind::Fold { .. } = terminal.kind {
            let pay = terminal.payoffs(None)[player];
            return self
                .compatible(player, reach_opp)
                .iter()
                .map(|c| pay * c)
                .collect();
        }
        if self.boards.list[board].cards.len() == 5 {
            return self.sweep(terminal, board, player, reach_opp);
        }
        self.deal(board, player, reach_opp, |child, opp| {
            self.leaf(terminal, child, player, opp)
        })
    }

    /// Average over the next card. `below` values one representative board from the opponent's
    /// reach there; its values are then permuted into every card of the group.
    pub(crate) fn deal<F>(
        &self,
        board: usize,
        player: usize,
        reach_opp: &[f64],
        mut below: F,
    ) -> Vec<f64>
    where
        F: FnMut(usize, &[f64]) -> Vec<f64>,
    {
        let count = self.boards.list[board].branches.len();
        let mut values = Vec::with_capacity(count);
        for branch in &self.boards.list[board].branches {
            let opp = remove(reach_opp, &self.hands[1 - player], branch.card);
            values.push(below(branch.board, &opp));
        }
        self.combine(board, player, &values)
    }

    /// The chance value from the values of the representative boards.
    fn combine(&self, board: usize, player: usize, values: &[Vec<f64>]) -> Vec<f64> {
        let here = &self.boards.list[board];
        // Cards left once both players hold two.
        let probability = 1.0 / (52 - here.cards.len() - 4) as f64;
        let mut out = vec![0.0; self.hands[player].len()];
        for (branch, value) in here.branches.iter().zip(values) {
            for member in &branch.members {
                for (h, (o, &from)) in out.iter_mut().zip(&member.map[player]).enumerate() {
                    if !blocked(self.hands[player][h], member.card) {
                        *o += probability * value[from];
                    }
                }
            }
        }
        out
    }

    /// Training pass for `player`: returns its counterfactual values and adjusts its regrets and
    /// strategy sums.
    fn update(
        &mut self,
        id: NodeId,
        board: usize,
        player: usize,
        reach_opp: &[f64],
        reach_own: &[f64],
    ) -> Vec<f64> {
        let (actor, edges): (usize, Vec<NodeId>) = match self.tree.node(id) {
            Some(PostflopNode::Terminal(t)) => return self.leaf(t, board, player, reach_opp),
            Some(PostflopNode::Chance { child, .. }) => {
                let child = *child;
                return self.update_chance(child, board, player, reach_opp, reach_own);
            }
            Some(PostflopNode::Decision(d)) => {
                (d.player.index(), d.edges.iter().map(|e| e.1).collect())
            }
            None => return vec![0.0; self.hands[player].len()],
        };
        let n = self.hands[actor].len();
        let (block, here) = self.place(board, edges.len() * n);
        let start = here.start;
        let sigma = normalise(&self.regrets[block][id][here], n);
        let mut node = vec![0.0; self.hands[player].len()];
        if actor != player {
            for (a, &child) in edges.iter().enumerate() {
                let reach = times(reach_opp, &sigma[a * n..(a + 1) * n]);
                let v = self.update(child, board, player, &reach, reach_own);
                for (o, x) in node.iter_mut().zip(&v) {
                    *o += x;
                }
            }
            return node;
        }
        let mut values = Vec::with_capacity(edges.len());
        for (a, &child) in edges.iter().enumerate() {
            let row = &sigma[a * n..(a + 1) * n];
            let own = times(reach_own, row);
            let v = self.update(child, board, player, reach_opp, &own);
            for ((o, x), p) in node.iter_mut().zip(&v).zip(row) {
                *o += x * p;
            }
            values.push(v);
        }
        let floor = self.variant.floors_regrets();
        let weight = self.variant.average_weight(self.iterations);
        for (a, v) in values.iter().enumerate() {
            let range = start + a * n..start + (a + 1) * n;
            for ((r, x), e) in self.regrets[block][id][range.clone()]
                .iter_mut()
                .zip(v)
                .zip(&node)
            {
                let updated = r.get() + (x - e);
                *r = R::of(if floor { updated.max(0.0) } else { updated });
            }
            for ((s, own), p) in self.strategy_sum[block][id][range]
                .iter_mut()
                .zip(reach_own)
                .zip(&sigma[a * n..(a + 1) * n])
            {
                *s = R::of(s.get() + weight * own * p);
            }
        }
        node
    }

    fn update_chance(
        &mut self,
        child: NodeId,
        board: usize,
        player: usize,
        reach_opp: &[f64],
        reach_own: &[f64],
    ) -> Vec<f64> {
        let count = self.boards.list[board].branches.len();
        let mut values = Vec::with_capacity(count);
        for i in 0..count {
            let branch = &self.boards.list[board].branches[i];
            let (card, next) = (branch.card, branch.board);
            let opp = remove(reach_opp, &self.hands[1 - player], card);
            let own = remove(reach_own, &self.hands[player], card);
            values.push(self.update(child, next, player, &opp, &own));
        }
        self.combine(board, player, &values)
    }

    /// Values of `player`'s hands under the average strategy, or against it with a best response.
    pub(crate) fn value(
        &self,
        id: NodeId,
        board: usize,
        player: usize,
        reach_opp: &[f64],
        best_response: bool,
    ) -> Vec<f64> {
        let decision = match self.tree.node(id) {
            Some(PostflopNode::Terminal(t)) => return self.leaf(t, board, player, reach_opp),
            Some(PostflopNode::Chance { child, .. }) => {
                return self.deal(board, player, reach_opp, |next, opp| {
                    self.value(*child, next, player, opp, best_response)
                });
            }
            Some(PostflopNode::Decision(d)) => d,
            None => return vec![0.0; self.hands[player].len()],
        };
        let actor = decision.player.index();
        let n = self.hands[actor].len();
        let (block, here) = self.place(board, decision.edges.len() * n);
        let sigma = normalise(&self.strategy_sum[block][id][here], n);
        let mine = actor == player;
        let initial = if mine && best_response {
            f64::NEG_INFINITY
        } else {
            0.0
        };
        let mut node = vec![initial; self.hands[player].len()];
        for (a, &(_, child)) in decision.edges.iter().enumerate() {
            let row = &sigma[a * n..(a + 1) * n];
            let v = if mine {
                self.value(child, board, player, reach_opp, best_response)
            } else {
                self.value(child, board, player, &times(reach_opp, row), best_response)
            };
            for (h, (o, x)) in node.iter_mut().zip(&v).enumerate() {
                if !mine {
                    *o += x;
                } else if best_response {
                    *o = o.max(*x);
                } else {
                    *o += x * row[h];
                }
            }
        }
        node
    }
}
