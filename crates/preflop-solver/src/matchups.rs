//! Class against class: deal counts and Monte Carlo equity.

use cards::{Card, Combo, HandClass, NUM_CLASSES};
use engine_core::EngineRng;
use hand_evaluator::evaluate_valid;

fn class_combos(index: usize) -> Vec<Combo> {
    HandClass::from_index(index).map_or_else(Vec::new, HandClass::combos)
}

/// Pairs of combos, one from each class, that do not share a card.
fn disjoint_pairs(i: usize, j: usize) -> Vec<(Combo, Combo)> {
    let (a, b) = (class_combos(i), class_combos(j));
    let mut out = Vec::new();
    for x in &a {
        for y in &b {
            if !x.cards().intersects(y.cards()) {
                out.push((*x, *y));
            }
        }
    }
    out
}

/// How many ordered deals (a combo for each player, no shared card) exist for each pair of
/// classes. Used as the weight of a class matchup, which keeps card removal exact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matchups {
    counts: Vec<u32>,
}

impl Matchups {
    /// Count every class pair (exact, a few milliseconds).
    pub fn new() -> Self {
        let combos: Vec<Vec<Combo>> = (0..NUM_CLASSES).map(class_combos).collect();
        let mut counts = vec![0u32; NUM_CLASSES * NUM_CLASSES];
        for (i, a) in combos.iter().enumerate() {
            for (j, b) in combos.iter().enumerate() {
                let n = a
                    .iter()
                    .flat_map(|x| b.iter().map(move |y| (x, y)))
                    .filter(|(x, y)| !x.cards().intersects(y.cards()))
                    .count();
                counts[i * NUM_CLASSES + j] = n as u32;
            }
        }
        Self { counts }
    }

    /// Ordered deals where player 0 holds class `i` and player 1 holds class `j`.
    pub fn count(&self, i: usize, j: usize) -> u32 {
        self.counts.get(i * NUM_CLASSES + j).copied().unwrap_or(0)
    }

    /// Sum over all class pairs; equals 1326 x 1225 (each combo has C(50,2) disjoint ones).
    pub fn total(&self) -> u64 {
        self.counts.iter().map(|&c| u64::from(c)).sum()
    }
}

impl Default for Matchups {
    fn default() -> Self {
        Self::new()
    }
}

/// Monte Carlo equity of one class against another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairEquity {
    /// Expected pot share of the first class (win 1, tie 1/2).
    pub equity: f64,
    /// Standard error of `equity`.
    pub std_error: f64,
    /// Deals sampled.
    pub samples: u64,
}

/// Equity of class `i` against class `j` over `samples` random deals, reproducible from `seed`.
///
/// Each deal picks uniformly among the non-conflicting combo pairs, then five distinct board cards
/// among the 48 left. Returns `None` for zero samples, an unknown class or a pair that cannot be
/// dealt. The random stream depends on `(seed, i, j)` only, so pairs can be computed in any order.
pub fn pair_equity(i: usize, j: usize, samples: u64, seed: u64) -> Option<PairEquity> {
    if samples == 0 {
        return None;
    }
    let pairs = disjoint_pairs(i, j);
    if pairs.is_empty() {
        return None;
    }
    let mut rng = EngineRng::stream(seed, &format!("preflop-equity-{i}-{j}"));
    let (mut sum, mut sum_sq) = (0.0f64, 0.0f64);
    let mut pool: Vec<Card> = Vec::with_capacity(52);
    for _ in 0..samples {
        let (a, b) = pairs[rng.below(pairs.len() as u64) as usize];
        let dead = a.cards().union(b.cards());
        pool.clear();
        pool.extend(Card::all().filter(|c| !dead.contains(*c)));
        for k in 0..5 {
            let r = k + rng.below((pool.len() - k) as u64) as usize;
            pool.swap(k, r);
        }
        let board = &pool[..5];
        let hand = |c: Combo| {
            let mut seven = [c.high(); 7];
            seven[1] = c.low();
            seven[2..].copy_from_slice(board);
            evaluate_valid(&seven)
        };
        let outcome = match hand(a).cmp(&hand(b)) {
            std::cmp::Ordering::Greater => 1.0,
            std::cmp::Ordering::Equal => 0.5,
            std::cmp::Ordering::Less => 0.0,
        };
        sum += outcome;
        sum_sq += outcome * outcome;
    }
    let n = samples as f64;
    let mean = sum / n;
    let variance = if samples > 1 {
        ((sum_sq / n - mean * mean) * n / (n - 1.0)).max(0.0)
    } else {
        0.0
    };
    Some(PairEquity {
        equity: mean,
        std_error: (variance / n).sqrt(),
        samples,
    })
}

/// Equity of every class against every other: `get(i, j) + get(j, i) = 1`.
///
/// Only the pairs with `i < j` are sampled; the rest follow by symmetry, and a class against
/// itself is exactly 1/2.
#[derive(Debug, Clone, PartialEq)]
pub struct EquityMatrix {
    values: Vec<f64>,
    samples: u64,
    seed: u64,
    max_std_error: f64,
}

impl EquityMatrix {
    /// Sample every class pair with `samples_per_pair` deals each.
    pub fn compute(samples_per_pair: u64, seed: u64) -> Self {
        let mut values = vec![0.5; NUM_CLASSES * NUM_CLASSES];
        let mut max_std_error = 0.0f64;
        for i in 0..NUM_CLASSES {
            for j in (i + 1)..NUM_CLASSES {
                if let Some(e) = pair_equity(i, j, samples_per_pair, seed) {
                    values[i * NUM_CLASSES + j] = e.equity;
                    values[j * NUM_CLASSES + i] = 1.0 - e.equity;
                    max_std_error = max_std_error.max(e.std_error);
                }
            }
        }
        Self {
            values,
            samples: samples_per_pair,
            seed,
            max_std_error,
        }
    }

    /// Equity of class `i` against class `j`; 1/2 for an unknown class.
    pub fn get(&self, i: usize, j: usize) -> f64 {
        self.values.get(i * NUM_CLASSES + j).copied().unwrap_or(0.5)
    }

    /// Deals sampled per class pair.
    pub fn samples_per_pair(&self) -> u64 {
        self.samples
    }

    /// Seed the matrix was built from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Largest standard error over all sampled pairs (recorded in results, issue 57).
    pub fn max_std_error(&self) -> f64 {
        self.max_std_error
    }
}
