//! Exact expected value, best response and exploitability.
//!
//! The best response of a player against a fixed strategy of the other is computed exactly: for
//! each of its information sets, states are grouped with the probability that the opponent and
//! chance lead there, and the action with the highest weighted value is chosen. Deeper sets are
//! decided first by recursion, which terminates because the game tree is finite.

use crate::game::{Game, NodeKind};
use crate::strategy::Strategy;
use std::collections::BTreeMap;

/// Expected payoff of `player` when both players follow `strategy`.
pub fn expected_value<G: Game>(game: &G, strategy: &Strategy, player: usize) -> f64 {
    ev(game, strategy, &game.root(), player)
}

fn ev<G: Game>(game: &G, strategy: &Strategy, state: &G::State, player: usize) -> f64 {
    match game.kind(state) {
        NodeKind::Terminal => game.utility(state, player),
        NodeKind::Chance => game
            .chance_outcomes(state)
            .iter()
            .map(|(next, p)| p * ev(game, strategy, next, player))
            .sum(),
        NodeKind::Player(_) => {
            let probs = strategy.probabilities(&game.info_set(state), game.num_actions(state));
            probs
                .iter()
                .enumerate()
                .map(|(a, p)| p * ev(game, strategy, &game.apply(state, a), player))
                .sum()
        }
    }
}

/// Payoff of `player` when it best-responds to `strategy` played by the other player.
pub fn best_response_value<G: Game>(game: &G, strategy: &Strategy, player: usize) -> f64 {
    let mut br = BestResponse {
        game,
        strategy,
        player,
        sets: BTreeMap::new(),
        choice: BTreeMap::new(),
    };
    br.collect(&game.root(), 1.0);
    br.value(&game.root())
}

/// Average of both players' best-response values against `strategy`, in the game's payoff units.
///
/// Zero exactly at a Nash equilibrium of a zero-sum game, positive otherwise.
pub fn exploitability<G: Game>(game: &G, strategy: &Strategy) -> f64 {
    (best_response_value(game, strategy, 0) + best_response_value(game, strategy, 1)) / 2.0
}

struct BestResponse<'a, G: Game> {
    game: &'a G,
    strategy: &'a Strategy,
    player: usize,
    /// For each information set of `player`: its states and the probability that the opponent
    /// and chance reach each (the player's own choices are left out).
    sets: BTreeMap<String, Vec<(G::State, f64)>>,
    choice: BTreeMap<String, usize>,
}

impl<G: Game> BestResponse<'_, G> {
    fn collect(&mut self, state: &G::State, reach: f64) {
        match self.game.kind(state) {
            NodeKind::Terminal => {}
            NodeKind::Chance => {
                for (next, p) in self.game.chance_outcomes(state) {
                    self.collect(&next, reach * p);
                }
            }
            NodeKind::Player(p) if p == self.player => {
                let key = self.game.info_set(state);
                self.sets
                    .entry(key)
                    .or_default()
                    .push((state.clone(), reach));
                for a in 0..self.game.num_actions(state) {
                    self.collect(&self.game.apply(state, a), reach);
                }
            }
            NodeKind::Player(_) => {
                let probs = self
                    .strategy
                    .probabilities(&self.game.info_set(state), self.game.num_actions(state));
                for (a, p) in probs.iter().enumerate() {
                    if *p > 0.0 {
                        self.collect(&self.game.apply(state, a), reach * p);
                    }
                }
            }
        }
    }

    fn value(&mut self, state: &G::State) -> f64 {
        match self.game.kind(state) {
            NodeKind::Terminal => self.game.utility(state, self.player),
            NodeKind::Chance => {
                let mut total = 0.0;
                for (next, p) in self.game.chance_outcomes(state) {
                    total += p * self.value(&next);
                }
                total
            }
            NodeKind::Player(p) if p == self.player => {
                let key = self.game.info_set(state);
                let action = self.choose(&key);
                self.value(&self.game.apply(state, action))
            }
            NodeKind::Player(_) => {
                let probs = self
                    .strategy
                    .probabilities(&self.game.info_set(state), self.game.num_actions(state));
                let mut total = 0.0;
                for (a, p) in probs.iter().enumerate() {
                    if *p > 0.0 {
                        total += p * self.value(&self.game.apply(state, a));
                    }
                }
                total
            }
        }
    }

    /// Best action at an information set of `player`; the first one wins ties.
    fn choose(&mut self, key: &str) -> usize {
        if let Some(action) = self.choice.get(key) {
            return *action;
        }
        let states = self.sets.get(key).cloned().unwrap_or_default();
        let actions = states
            .first()
            .map_or(0, |(state, _)| self.game.num_actions(state));
        let mut best = (0, f64::NEG_INFINITY);
        for a in 0..actions {
            let mut total = 0.0;
            for (state, reach) in &states {
                total += reach * self.value(&self.game.apply(state, a));
            }
            if total > best.1 {
                best = (a, total);
            }
        }
        self.choice.insert(key.to_string(), best.0);
        best.0
    }
}
