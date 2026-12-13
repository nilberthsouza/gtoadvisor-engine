//! Vectorised CFR, values and best response.

use crate::boards::{Boards, NO_UNIT};
use crate::parallel;
use crate::storage::{Dense, Scaled, Storage};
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
    /// Expected payoff of each when it best-responds to the other, hand by hand: an abstracted
    /// strategy is measured against the unabstracted game.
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

/// Card abstraction: the most strategy buckets per street (flop, turn, river). Hands of a board
/// are ordered by their share of the pot against the opponent's starting range, over all cards to
/// come, and split into that many groups that play alike. `None` keeps every hand apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Buckets(pub [Option<usize>; 3]);

/// The solver as used: `f32` storage.
pub type PostflopSolver = CfrRun<Dense<f32>>;

/// The same with `f64` storage, to measure what `f32` costs. Twice the memory.
pub type PreciseSolver = CfrRun<Dense<f64>>;

/// The same with 16-bit storage: half the memory, slightly less accurate.
pub type CompactSolver = CfrRun<Scaled>;

/// What does not change while solving.
pub(crate) struct Spot {
    pub tree: PostflopTree,
    pub hands: [Vec<Combo>; 2],
    pub weights: [Vec<f64>; 2],
    /// `same[p][h]`: the index of hand `h` of player `p` in the other range, if it is there.
    same: [Vec<Option<usize>>; 2],
    pub boards: Boards,
    total: f64,
    pot: u64,
}

/// The values of one block of boards, per node of the betting tree.
pub(crate) struct Block<S> {
    regrets: Vec<S>,
    pub sums: Vec<S>,
}

/// A CFR run on one tree and one pair of ranges. Deterministic: the number of threads changes
/// how long it takes, never a bit of the result.
pub struct CfrRun<S: Storage> {
    pub(crate) spot: Spot,
    /// One per storage block of the run-outs.
    pub(crate) blocks: Vec<Block<S>>,
    variant: Variant,
    iterations: u64,
    threads: usize,
}

/// The constants of one training pass.
#[derive(Clone, Copy)]
struct Pass {
    player: usize,
    floor: bool,
    weight: f64,
    discount: Option<(f64, f64)>,
}

/// Where a chance node of the starting board is reached: what follows it and the reaches there.
struct Job {
    child: NodeId,
    opp: Vec<f64>,
    own: Vec<f64>,
}

/// Values of the starting board's chance nodes, already computed, in traversal order. `None`
/// below the first card, where a chance node is computed when it is reached.
type Ready = Option<std::vec::IntoIter<Vec<f64>>>;

/// Regret matching, or normalisation of strategy sums: per unit over the actions, uniform when a
/// unit has nothing positive. The block and the result are indexed `action * units + unit`.
fn normalise(block: &[f64], units: usize) -> Vec<f64> {
    if units == 0 {
        return Vec::new();
    }
    let actions = block.len() / units;
    let mut totals = vec![0.0; units];
    for row in block.chunks_exact(units) {
        for (t, &x) in totals.iter_mut().zip(row) {
            *t += x.max(0.0);
        }
    }
    let uniform = 1.0 / actions.max(1) as f64;
    let mut out = Vec::with_capacity(block.len());
    for row in block.chunks_exact(units) {
        out.extend(row.iter().zip(&totals).map(|(&x, &total)| {
            if total > 0.0 {
                x.max(0.0) / total
            } else {
                uniform
            }
        }));
    }
    out
}

/// Spread the probabilities of units to hands, `action * hands + hand`. A hand that does not fit
/// the board plays uniformly; nothing ever reaches it.
fn expand(sigma: &[f64], actions: usize, units: &[u32], count: usize) -> Vec<f64> {
    let uniform = 1.0 / actions.max(1) as f64;
    let mut out = Vec::with_capacity(actions * units.len());
    for a in 0..actions {
        out.extend(units.iter().map(|&u| {
            if u == NO_UNIT {
                uniform
            } else {
                sigma[a * count + u as usize]
            }
        }));
    }
    out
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

impl Spot {
    fn new(tree: PostflopTree, ranges: &SpotRanges) -> Result<Spot> {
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
        let pot = match tree.node(PostflopTree::ROOT) {
            Some(PostflopNode::Decision(d)) => d.pot,
            _ => {
                return Err(EngineError::internal(
                    "the tree does not start at a decision",
                ))
            }
        };
        Ok(Spot {
            tree,
            hands,
            weights,
            same,
            boards,
            total,
            pot,
        })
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

    /// Showdown on a river board paying `[win, lose, tie]`: sweep both ranges from weakest to
    /// strongest and back. Only hands that fit the board are visited.
    fn sweep(&self, pay: [f64; 3], board: usize, player: usize, reach_opp: &[f64]) -> Vec<f64> {
        let [win, lose, tie] = pay;
        let mine = &self.boards.list[board].order[player];
        let theirs = &self.boards.list[board].order[1 - player];
        let hands = &self.hands[player];
        let opponent = &self.hands[1 - player];
        let mut out = self.compatible(player, reach_opp);
        for value in &mut out {
            *value *= tie;
        }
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

    /// Showdown from any board, dealing the cards still to come.
    fn showdown(
        &self,
        pay: [f64; 3],
        board: usize,
        player: usize,
        reach_opp: &[f64],
        threads: usize,
    ) -> Vec<f64> {
        if self.boards.list[board].cards.len() == 5 {
            return self.sweep(pay, board, player, reach_opp);
        }
        self.deal(board, player, reach_opp, threads, |child, opp| {
            self.showdown(pay, child, player, opp, 1)
        })
    }

    /// Value of a leaf for each hand of `player`.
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
        let if_oop = terminal.payoffs(Some(Side::Oop))[player];
        let if_ip = terminal.payoffs(Some(Side::Ip))[player];
        let (win, lose) = if player == 0 {
            (if_oop, if_ip)
        } else {
            (if_ip, if_oop)
        };
        let pay = [win, lose, terminal.payoffs(None)[player]];
        self.showdown(pay, board, player, reach_opp, 1)
    }

    /// Average over the next card. `below` values one representative board from the opponent's
    /// reach there; its values are then permuted into every card of the group. The first card
    /// dealt may be worked on in parallel.
    fn deal<F>(
        &self,
        board: usize,
        player: usize,
        reach_opp: &[f64],
        threads: usize,
        below: F,
    ) -> Vec<f64>
    where
        F: Fn(usize, &[f64]) -> Vec<f64> + Sync,
    {
        let branches: Vec<(Card, usize)> = self.boards.list[board]
            .branches
            .iter()
            .map(|b| (b.card, b.board))
            .collect();
        let threads = if board == 0 { threads } else { 1 };
        let values = parallel::map(threads, branches, |(card, next)| {
            below(next, &remove(reach_opp, &self.hands[1 - player], card))
        });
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

    /// Each hand's share of the pot on a board against the opponent's starting range.
    fn equity(&self, board: usize, player: usize, threads: usize) -> Vec<f64> {
        let mut reach = self.weights[1 - player].clone();
        for &card in &self.boards.list[board].cards {
            reach = remove(&reach, &self.hands[1 - player], card);
        }
        let share = self.showdown([1.0, 0.0, 0.5], board, player, &reach, threads);
        let against = self.compatible(player, &reach);
        share
            .iter()
            .zip(&against)
            .map(|(s, a)| if *a > 0.0 { s / a } else { 0.0 })
            .collect()
    }

    /// Group the hands of every board on a bucketed street.
    fn abstract_cards(&mut self, buckets: Buckets, threads: usize) -> Result<()> {
        if buckets.0.contains(&Some(0)) {
            return Err(EngineError::invalid_request(
                "a street needs at least one bucket",
            ));
        }
        for board in 0..self.boards.list.len() {
            let Some(limit) = buckets.0[self.boards.list[board].cards.len() - 3] else {
                continue;
            };
            for player in 0..2 {
                let equity = self.equity(board, player, threads);
                self.boards.bucket(board, player, &equity, limit);
            }
        }
        Ok(())
    }
}

impl<S: Storage> CfrRun<S> {
    /// Allocate a run. Check the size with `game_tree::estimate` first: this allocates it all.
    pub fn new(tree: PostflopTree, ranges: &SpotRanges, variant: Variant) -> Result<Self> {
        Self::with_buckets(tree, ranges, variant, Buckets::default())
    }

    /// A run with a card abstraction.
    pub fn with_buckets(
        tree: PostflopTree,
        ranges: &SpotRanges,
        variant: Variant,
        buckets: Buckets,
    ) -> Result<Self> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut spot = Spot::new(tree, ranges)?;
        spot.abstract_cards(buckets, threads)?;
        spot.boards.lay_out();
        let start = spot.tree.board().len();
        let empty = || Block {
            regrets: Vec::with_capacity(spot.tree.len()),
            sums: Vec::with_capacity(spot.tree.len()),
        };
        let mut blocks: Vec<Block<S>> = spot.boards.blocks.iter().map(|_| empty()).collect();
        for id in 0..spot.tree.len() {
            let decision = match spot.tree.node(id) {
                Some(PostflopNode::Decision(d)) => Some(d),
                Some(_) => None,
                None => return Err(EngineError::internal("missing tree node")),
            };
            for (block, sizes) in blocks.iter_mut().zip(&spot.boards.blocks) {
                let (values, slots) = decision.map_or((0, 0), |d| {
                    let depth = d.street.board_len() - start;
                    let units = sizes.units[depth][d.player.index()];
                    (d.edges.len() * units, sizes.boards[depth])
                });
                block.regrets.push(S::zeros(values, slots));
                block.sums.push(S::zeros(values, slots));
            }
        }
        Ok(CfrRun {
            spot,
            blocks,
            variant,
            iterations: 0,
            threads,
        })
    }

    /// Use at most this many threads (all cores by default). It does not change any result.
    pub fn set_threads(&mut self, threads: usize) {
        self.threads = threads.max(1);
    }

    /// Iterations completed.
    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    /// The tree being solved.
    pub fn tree(&self) -> &PostflopTree {
        &self.spot.tree
    }

    /// Bytes held by regrets and strategy sums.
    pub fn memory_bytes(&self) -> u64 {
        self.blocks
            .iter()
            .flat_map(|b| b.regrets.iter().chain(&b.sums))
            .map(|s| s.bytes() as u64)
            .sum()
    }

    /// Number of boards solved on the starting street and on each later one.
    pub fn boards_per_street(&self) -> Vec<u64> {
        let cards = self.spot.tree.board().len();
        (cards..=5)
            .map(|n| {
                let list = &self.spot.boards.list;
                list.iter().filter(|b| b.cards.len() == n).count() as u64
            })
            .collect()
    }

    /// One iteration: a pass updating OOP, then one updating IP.
    pub fn iterate(&mut self) {
        self.iterations += 1;
        for player in 0..2 {
            let pass = Pass {
                player,
                floor: self.variant.floors_regrets(),
                weight: self.variant.average_weight(self.iterations),
                discount: self.variant.regret_discount(self.iterations),
            };
            self.pass(pass);
        }
    }

    /// One traversal for one player. The starting board is walked down to every chance node,
    /// then each first card is solved under all of them (in parallel, as each card has its own
    /// storage), and the starting board is walked again with those values.
    fn pass(&mut self, pass: Pass) {
        let spot = &self.spot;
        let player = pass.player;
        let root = PostflopTree::ROOT;
        let opponent = spot.weights[1 - player].clone();
        let own = vec![1.0; spot.hands[player].len()];
        let Some((first, rest)) = self.blocks.split_first_mut() else {
            return;
        };
        let mut jobs = Vec::new();
        if !rest.is_empty() {
            frontier(spot, pass, root, &opponent, &own, first, &mut jobs);
        }
        let work: Vec<_> = spot.boards.list[0]
            .branches
            .iter()
            .zip(rest.iter_mut())
            .collect();
        let mut per_card: Vec<_> = parallel::map(self.threads, work, |(branch, block)| {
            jobs.iter()
                .map(|job| {
                    let opp = remove(&job.opp, &spot.hands[1 - player], branch.card);
                    let own = remove(&job.own, &spot.hands[player], branch.card);
                    let (child, board) = (job.child, branch.board);
                    update(spot, pass, child, board, &opp, &own, block, &mut None)
                })
                .collect::<Vec<_>>()
                .into_iter()
        });
        let combined: Vec<Vec<f64>> = (0..jobs.len())
            .map(|_| {
                let values: Vec<Vec<f64>> = per_card
                    .iter_mut()
                    .map(|card| card.next().unwrap_or_default())
                    .collect();
                spot.combine(0, player, &values)
            })
            .collect();
        let mut ready = (!jobs.is_empty()).then(|| combined.into_iter());
        update(spot, pass, root, 0, &opponent, &own, first, &mut ready);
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
            let opponent = &self.spot.weights[1 - player];
            for (best, out) in [(false, &mut value), (true, &mut best_response)] {
                let v = self.value(PostflopTree::ROOT, 0, player, opponent, best);
                out[player] = self.spot.weights[player]
                    .iter()
                    .zip(&v)
                    .map(|(w, v)| w * v)
                    .sum::<f64>()
                    / self.spot.total;
            }
        }
        Evaluation {
            value,
            best_response,
            exploitability: ((best_response[0] - value[0]) + (best_response[1] - value[1])) / 2.0,
            pot: self.spot.pot,
        }
    }

    /// The average strategy of a node on a board, `action * hands + hand` for the actor.
    pub(crate) fn average(
        &self,
        id: NodeId,
        board: usize,
        actions: usize,
        actor: usize,
    ) -> Vec<f64> {
        let here = &self.spot.boards.list[board];
        let count = here.count[actor];
        let start = actions * here.start[actor];
        let sums = self.blocks[here.block].sums[id].load(here.slot, start, actions * count);
        expand(&normalise(&sums, count), actions, &here.units[actor], count)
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
        let spot = &self.spot;
        let decision = match spot.tree.node(id) {
            Some(PostflopNode::Terminal(t)) => return spot.leaf(t, board, player, reach_opp),
            Some(PostflopNode::Chance { child, .. }) => {
                return spot.deal(board, player, reach_opp, self.threads, |next, opp| {
                    self.value(*child, next, player, opp, best_response)
                });
            }
            Some(PostflopNode::Decision(d)) => d,
            None => return vec![0.0; spot.hands[player].len()],
        };
        let actor = decision.player.index();
        let n = spot.hands[actor].len();
        let sigma = self.average(id, board, decision.edges.len(), actor);
        let mine = actor == player;
        let initial = if mine && best_response {
            f64::NEG_INFINITY
        } else {
            0.0
        };
        let mut node = vec![initial; spot.hands[player].len()];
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

/// The strategy regret matching plays now, `action * hands + hand`, and the regrets behind it.
fn playing<S: Storage>(
    spot: &Spot,
    node: (NodeId, usize),
    actions: usize,
    actor: usize,
    block: &Block<S>,
) -> (Vec<f64>, Vec<f64>) {
    let (id, board) = node;
    let here = &spot.boards.list[board];
    let count = here.count[actor];
    let start = actions * here.start[actor];
    let regrets = block.regrets[id].load(here.slot, start, actions * count);
    let sigma = expand(
        &normalise(&regrets, count),
        actions,
        &here.units[actor],
        count,
    );
    (sigma, regrets)
}

/// Walk the starting board and collect its chance nodes in the order [`update`] meets them.
fn frontier<S: Storage>(
    spot: &Spot,
    pass: Pass,
    id: NodeId,
    reach_opp: &[f64],
    reach_own: &[f64],
    block: &Block<S>,
    jobs: &mut Vec<Job>,
) {
    let decision = match spot.tree.node(id) {
        Some(PostflopNode::Chance { child, .. }) => {
            jobs.push(Job {
                child: *child,
                opp: reach_opp.to_vec(),
                own: reach_own.to_vec(),
            });
            return;
        }
        Some(PostflopNode::Decision(d)) => d,
        _ => return,
    };
    let actor = decision.player.index();
    let n = spot.hands[actor].len();
    let (sigma, _) = playing(spot, (id, 0), decision.edges.len(), actor, block);
    for (a, &(_, child)) in decision.edges.iter().enumerate() {
        let row = &sigma[a * n..(a + 1) * n];
        if actor == pass.player {
            let own = times(reach_own, row);
            frontier(spot, pass, child, reach_opp, &own, block, jobs);
        } else {
            let opp = times(reach_opp, row);
            frontier(spot, pass, child, &opp, reach_own, block, jobs);
        }
    }
}

/// Training pass for `pass.player`: returns its counterfactual values and adjusts its regrets and
/// strategy sums. `current` holds the block of `board`.
#[allow(clippy::too_many_arguments)]
fn update<S: Storage>(
    spot: &Spot,
    pass: Pass,
    id: NodeId,
    board: usize,
    reach_opp: &[f64],
    reach_own: &[f64],
    current: &mut Block<S>,
    ready: &mut Ready,
) -> Vec<f64> {
    let player = pass.player;
    let decision = match spot.tree.node(id) {
        Some(PostflopNode::Terminal(t)) => return spot.leaf(t, board, player, reach_opp),
        Some(PostflopNode::Chance { child, .. }) => {
            if let Some(values) = ready {
                return values.next().unwrap_or_default();
            }
            let values: Vec<Vec<f64>> = spot.boards.list[board]
                .branches
                .iter()
                .map(|b| {
                    let opp = remove(reach_opp, &spot.hands[1 - player], b.card);
                    let own = remove(reach_own, &spot.hands[player], b.card);
                    update(spot, pass, *child, b.board, &opp, &own, current, &mut None)
                })
                .collect();
            return spot.combine(board, player, &values);
        }
        Some(PostflopNode::Decision(d)) => d,
        None => return vec![0.0; spot.hands[player].len()],
    };
    let actor = decision.player.index();
    let actions = decision.edges.len();
    let here = &spot.boards.list[board];
    let n = spot.hands[actor].len();
    let count = here.count[actor];
    let (start, length) = (actions * here.start[actor], actions * count);
    let (sigma, mut regrets) = playing(spot, (id, board), actions, actor, current);
    let mut node = vec![0.0; spot.hands[player].len()];
    if actor != player {
        for (a, &(_, child)) in decision.edges.iter().enumerate() {
            let reach = times(reach_opp, &sigma[a * n..(a + 1) * n]);
            let v = update(spot, pass, child, board, &reach, reach_own, current, ready);
            for (o, x) in node.iter_mut().zip(&v) {
                *o += x;
            }
        }
        return node;
    }
    let mut values = Vec::with_capacity(actions);
    for (a, &(_, child)) in decision.edges.iter().enumerate() {
        let row = &sigma[a * n..(a + 1) * n];
        let own = times(reach_own, row);
        let v = update(spot, pass, child, board, reach_opp, &own, current, ready);
        for ((o, x), p) in node.iter_mut().zip(&v).zip(row) {
            *o += x * p;
        }
        values.push(v);
    }

    // Hands that share a unit add up, each weighted by how often it is dealt.
    let units = &here.units[actor];
    let weigh = here.shared[actor];
    let mut gain = vec![0.0; length];
    let mut played = vec![0.0; length];
    for (a, v) in values.iter().enumerate() {
        let row = &sigma[a * n..(a + 1) * n];
        for (h, &u) in units.iter().enumerate() {
            if u == NO_UNIT {
                continue;
            }
            let w = if weigh { spot.weights[actor][h] } else { 1.0 };
            let at = a * count + u as usize;
            gain[at] += w * (v[h] - node[h]);
            played[at] += w * reach_own[h] * row[h];
        }
    }
    for (r, g) in regrets.iter_mut().zip(&gain) {
        *r += g;
        if pass.floor && *r < 0.0 {
            *r = 0.0;
        }
        // Discounting here touches each slot once per iteration, like a separate pass would.
        if let Some((positive, negative)) = pass.discount {
            *r *= if *r > 0.0 { positive } else { negative };
        }
    }
    current.regrets[id].save(here.slot, start, &regrets);
    let mut sums = current.sums[id].load(here.slot, start, length);
    for (s, p) in sums.iter_mut().zip(&played) {
        *s += pass.weight * p;
    }
    current.sums[id].save(here.slot, start, &sums);
    node
}
