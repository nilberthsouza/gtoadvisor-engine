//! CFR, CFR+ and DCFR with alternating updates over the full game tree.

use crate::game::{Game, NodeKind};
use crate::strategy::Strategy;
use std::collections::BTreeMap;

/// Which regret-minimisation rule to use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Variant {
    /// Vanilla CFR: regrets accumulate, the average strategy is uniformly weighted.
    Cfr,
    /// CFR+ (Tammelin 2014): regrets floored at zero, average weighted linearly by iteration.
    CfrPlus,
    /// Discounted CFR (Brown and Sandholm 2019): positive regrets scaled by `t^a / (t^a + 1)`,
    /// negative by `t^b / (t^b + 1)` after iteration `t`, average weighted by `t^g`.
    Dcfr {
        /// Discount exponent for positive regrets.
        alpha: f64,
        /// Discount exponent for negative regrets.
        beta: f64,
        /// Weight exponent of the average strategy.
        gamma: f64,
    },
}

impl Variant {
    /// DCFR with the parameters recommended by its authors (1.5, 0, 2).
    pub const fn dcfr() -> Self {
        Self::Dcfr {
            alpha: 1.5,
            beta: 0.0,
            gamma: 2.0,
        }
    }
}

impl Variant {
    /// True when regrets are floored at zero after every update (CFR+).
    pub fn floors_regrets(self) -> bool {
        matches!(self, Self::CfrPlus)
    }

    /// Weight of iteration `t` (1-based) in the average strategy.
    pub fn average_weight(self, t: u64) -> f64 {
        let t = t as f64;
        match self {
            Self::Cfr => 1.0,
            Self::CfrPlus => t,
            Self::Dcfr { gamma, .. } => t.powf(gamma),
        }
    }

    /// Factors applied to positive and negative regrets after iteration `t`, if any (DCFR).
    pub fn regret_discount(self, t: u64) -> Option<(f64, f64)> {
        match self {
            Self::Dcfr { alpha, beta, .. } => {
                let t = t as f64;
                Some((
                    t.powf(alpha) / (t.powf(alpha) + 1.0),
                    t.powf(beta) / (t.powf(beta) + 1.0),
                ))
            }
            _ => None,
        }
    }
}

/// Probabilities proportional to the positive part of `regrets`; uniform when none is positive.
pub fn regret_matching(regrets: &[f64]) -> Vec<f64> {
    let positive: f64 = regrets.iter().map(|r| r.max(0.0)).sum();
    if positive > 0.0 {
        regrets.iter().map(|r| r.max(0.0) / positive).collect()
    } else {
        vec![1.0 / regrets.len().max(1) as f64; regrets.len()]
    }
}

/// A CFR run on one game.
pub struct Solver<G: Game> {
    game: G,
    variant: Variant,
    regrets: BTreeMap<String, Vec<f64>>,
    strategy_sum: BTreeMap<String, Vec<f64>>,
    iterations: u64,
}

impl<G: Game> Solver<G> {
    /// A fresh run: no regrets, no iterations.
    pub fn new(game: G, variant: Variant) -> Self {
        Self {
            game,
            variant,
            regrets: BTreeMap::new(),
            strategy_sum: BTreeMap::new(),
            iterations: 0,
        }
    }

    /// Iterations completed so far.
    pub fn iterations(&self) -> u64 {
        self.iterations
    }

    /// One iteration: a traversal updating player 0, then one updating player 1.
    pub fn iterate(&mut self) {
        self.iterations += 1;
        let root = self.game.root();
        for player in 0..2 {
            self.walk(&root, player, 1.0, 1.0);
        }
        self.discount();
    }

    /// Run `count` more iterations.
    pub fn run(&mut self, count: u64) {
        for _ in 0..count {
            self.iterate();
        }
    }

    /// The average strategy: the one whose exploitability falls as iterations grow.
    pub fn average_strategy(&self) -> Strategy {
        let mut strategy = Strategy::new();
        for (key, sums) in &self.strategy_sum {
            let total: f64 = sums.iter().sum();
            let probs = if total > 0.0 {
                sums.iter().map(|s| s / total).collect()
            } else {
                vec![1.0 / sums.len().max(1) as f64; sums.len()]
            };
            strategy.insert(key.clone(), probs);
        }
        strategy
    }

    /// The strategy regret matching would play next. It need not converge.
    pub fn current_strategy(&self) -> Strategy {
        let mut strategy = Strategy::new();
        for (key, regrets) in &self.regrets {
            strategy.insert(key.clone(), regret_matching(regrets));
        }
        strategy
    }

    fn current(&self, key: &str, actions: usize) -> Vec<f64> {
        match self.regrets.get(key) {
            Some(r) => regret_matching(r),
            None => vec![1.0 / actions.max(1) as f64; actions],
        }
    }

    /// Weight of this iteration's contribution to the average strategy.
    fn weight(&self) -> f64 {
        self.variant.average_weight(self.iterations)
    }

    fn walk(&mut self, state: &G::State, update: usize, reach_self: f64, reach_other: f64) -> f64 {
        match self.game.kind(state) {
            NodeKind::Terminal => self.game.utility(state, update),
            NodeKind::Chance => {
                let mut value = 0.0;
                for (next, p) in self.game.chance_outcomes(state) {
                    value += p * self.walk(&next, update, reach_self, reach_other * p);
                }
                value
            }
            NodeKind::Player(player) => {
                let actions = self.game.num_actions(state);
                let key = self.game.info_set(state);
                let sigma = self.current(&key, actions);
                if player == update {
                    self.walk_own(state, key, &sigma, update, reach_self, reach_other)
                } else {
                    let mut value = 0.0;
                    for (a, p) in sigma.iter().enumerate() {
                        if *p > 0.0 {
                            let child = self.game.apply(state, a);
                            value += p * self.walk(&child, update, reach_self, reach_other * p);
                        }
                    }
                    value
                }
            }
        }
    }

    /// A node of the player being updated: compute action values, then regrets and average.
    fn walk_own(
        &mut self,
        state: &G::State,
        key: String,
        sigma: &[f64],
        update: usize,
        reach_self: f64,
        reach_other: f64,
    ) -> f64 {
        let mut values = Vec::with_capacity(sigma.len());
        let mut node = 0.0;
        for (a, p) in sigma.iter().enumerate() {
            let child = self.game.apply(state, a);
            let v = self.walk(&child, update, reach_self * p, reach_other);
            node += p * v;
            values.push(v);
        }
        let floor = self.variant.floors_regrets();
        let regrets = self
            .regrets
            .entry(key.clone())
            .or_insert_with(|| vec![0.0; sigma.len()]);
        for (r, v) in regrets.iter_mut().zip(&values) {
            *r += reach_other * (v - node);
            if floor && *r < 0.0 {
                *r = 0.0;
            }
        }
        let weight = self.weight();
        let sums = self
            .strategy_sum
            .entry(key)
            .or_insert_with(|| vec![0.0; sigma.len()]);
        for (s, p) in sums.iter_mut().zip(sigma) {
            *s += weight * reach_self * p;
        }
        node
    }

    /// DCFR scales the regrets after each iteration; the other variants do nothing here.
    fn discount(&mut self) {
        if let Some((positive, negative)) = self.variant.regret_discount(self.iterations) {
            for regrets in self.regrets.values_mut() {
                for r in regrets.iter_mut() {
                    *r *= if *r > 0.0 { positive } else { negative };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regret_matching_normalises_positive_regrets() {
        let p = regret_matching(&[3.0, 1.0, -5.0]);
        assert_eq!(p, vec![0.75, 0.25, 0.0]);
    }

    #[test]
    fn regret_matching_is_uniform_without_positive_regret() {
        assert_eq!(regret_matching(&[-1.0, -2.0]), vec![0.5, 0.5]);
        assert_eq!(regret_matching(&[0.0, 0.0, 0.0, 0.0]), vec![0.25; 4]);
        assert!(regret_matching(&[]).is_empty());
    }

    #[test]
    fn regret_matching_sums_to_one() {
        let p = regret_matching(&[0.3, 7.1, 2.2, -4.0, 0.0]);
        assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn variant_rules() {
        assert!(Variant::CfrPlus.floors_regrets() && !Variant::Cfr.floors_regrets());
        assert_eq!(Variant::Cfr.average_weight(7), 1.0);
        assert_eq!(Variant::CfrPlus.average_weight(7), 7.0);
        assert_eq!(Variant::dcfr().average_weight(3), 9.0);
        assert_eq!(Variant::Cfr.regret_discount(5), None);
        let (pos, neg) = Variant::dcfr().regret_discount(1).unwrap_or((0.0, 0.0));
        assert_eq!((pos, neg), (0.5, 0.5));
    }

    #[test]
    fn dcfr_default_parameters_are_the_published_ones() {
        assert_eq!(
            Variant::dcfr(),
            Variant::Dcfr {
                alpha: 1.5,
                beta: 0.0,
                gamma: 2.0
            }
        );
    }
}
