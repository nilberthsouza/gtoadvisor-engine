//! Equity of two to nine ranges, with card removal.
//!
//! Equity is a player's expected share of the pot at showdown: a win counts 1, a tie among `m`
//! players counts `1/m`. It is **not** a strategy and says nothing about optimal play
//! (`docs/MATHEMATICAL_MODEL.md`).
//!
//! Two methods:
//! - [`equity_exact`] enumerates every combo assignment and every run-out. Exact, but its cost is
//!   the product of the range sizes times the number of run-outs, so it refuses work above a
//!   limit the caller sets.
//! - [`equity_monte_carlo`] samples assignments (by weight) and run-outs with a seeded RNG and
//!   reports the standard error and a 95% confidence interval of each player's equity.
//!
//! Both condition on the players holding distinct cards, weighting each assignment by the product
//! of the players' combo weights, so they estimate the same quantity.

// Per-player arrays are indexed in lockstep on purpose; zipping five slices would be less clear.
#![allow(clippy::needless_range_loop)]

use cards::{Card, CardSet, Combo, Rank, Suit};
use engine_core::{EngineError, EngineRng, ErrorCode, Result};
use hand_evaluator::{evaluate_valid, HandRank};
use ranges::Range;

const MAX_PLAYERS: usize = 9;
const PLACEHOLDER: Card = Card::new(Rank::TWO, Suit::Clubs);
/// Consecutive rejected deals after which Monte Carlo gives up.
const MAX_REJECTIONS: u32 = 1_000_000;

/// One player's result.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerEquity {
    /// Expected share of the pot (wins plus split ties).
    pub equity: f64,
    /// Probability of winning outright.
    pub win: f64,
    /// Probability of tying (sharing the pot with at least one other player).
    pub tie: f64,
    /// Standard error of `equity` (Monte Carlo only).
    pub std_error: Option<f64>,
    /// 95% confidence interval of `equity`, clamped to `[0, 1]` (Monte Carlo only).
    pub ci95: Option<(f64, f64)>,
}

/// Result of an equity computation.
#[derive(Debug, Clone, PartialEq)]
pub struct EquityResult {
    /// One entry per input range, in order.
    pub players: Vec<PlayerEquity>,
    /// True for exact enumeration.
    pub exact: bool,
    /// Outcomes evaluated: enumerated run-outs, or Monte Carlo samples.
    pub samples: u64,
    /// Seed used (Monte Carlo only).
    pub seed: Option<u64>,
}

fn err(msg: impl Into<String>) -> EngineError {
    EngineError::invalid_request(msg)
}

fn prepare(ranges: &[Range], board: &[Card]) -> Result<CardSet> {
    if !(2..=MAX_PLAYERS).contains(&ranges.len()) {
        return Err(err(format!(
            "equity needs 2 to {MAX_PLAYERS} ranges, got {}",
            ranges.len()
        )));
    }
    if ![0, 3, 4, 5].contains(&board.len()) {
        return Err(err(format!(
            "a board has 0, 3, 4 or 5 cards, got {}",
            board.len()
        )));
    }
    CardSet::from_cards(board)
}

fn effective_combos(ranges: &[Range], dead: CardSet) -> Result<Vec<Vec<(Combo, f64)>>> {
    let mut out = Vec::with_capacity(ranges.len());
    for (i, range) in ranges.iter().enumerate() {
        let combos: Vec<(Combo, f64)> = range.without(dead).combos().collect();
        if combos.is_empty() {
            return Err(err(format!(
                "range {i} has no combos left after removing board cards"
            )));
        }
        out.push(combos);
    }
    Ok(out)
}

fn binomial(n: u64, k: u64) -> u128 {
    if k > n {
        return 0;
    }
    let mut result: u128 = 1;
    for i in 0..k {
        result = result * u128::from(n - i) / u128::from(i + 1);
    }
    result
}

/// Calls `f` with every `k`-card combination of `items`.
fn for_each_combination(items: &[Card], k: usize, f: &mut impl FnMut(&[Card])) {
    let n = items.len();
    if k > n {
        return;
    }
    if k == 0 {
        f(&[]);
        return;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    let mut buf = vec![PLACEHOLDER; k];
    loop {
        for (slot, &i) in buf.iter_mut().zip(&idx) {
            *slot = items[i];
        }
        f(&buf);
        let mut i = k;
        loop {
            if i == 0 {
                return;
            }
            i -= 1;
            if idx[i] < i + n - k {
                break;
            }
        }
        idx[i] += 1;
        for j in i + 1..k {
            idx[j] = idx[j - 1] + 1;
        }
    }
}

/// Rank every player's seven cards and add the outcome to the tallies.
/// `win`, `tie` and `share` are indexed by player.
fn tally(
    holes: &[Combo],
    board5: &[Card; 5],
    win: &mut [f64; MAX_PLAYERS],
    tie: &mut [f64; MAX_PLAYERS],
    share: &mut [f64; MAX_PLAYERS],
) {
    let mut ranks = [HandRank::default(); MAX_PLAYERS];
    let mut best = HandRank::default();
    for (p, hole) in holes.iter().enumerate() {
        let seven = [
            hole.high(),
            hole.low(),
            board5[0],
            board5[1],
            board5[2],
            board5[3],
            board5[4],
        ];
        ranks[p] = evaluate_valid(&seven);
        if ranks[p] > best {
            best = ranks[p];
        }
    }
    let winners = ranks[..holes.len()].iter().filter(|&&r| r == best).count();
    for (p, &r) in ranks[..holes.len()].iter().enumerate() {
        if r == best {
            if winners == 1 {
                win[p] += 1.0;
            } else {
                tie[p] += 1.0;
            }
            share[p] += 1.0 / winners as f64;
        }
    }
}

// ---- exact -------------------------------------------------------------------------------------

struct Exact<'a> {
    eff: &'a [Vec<(Combo, f64)>],
    board: &'a [Card],
    missing: usize,
    chosen: Vec<Combo>,
    win: [f64; MAX_PLAYERS],
    tie: [f64; MAX_PLAYERS],
    share: [f64; MAX_PLAYERS],
    total: f64,
    outcomes: u64,
}

impl Exact<'_> {
    fn assign(&mut self, p: usize, dead: CardSet, weight: f64) {
        let eff = self.eff;
        if p == eff.len() {
            self.run_outs(dead, weight);
            return;
        }
        for &(combo, w) in &eff[p] {
            if combo.conflicts_with(dead) {
                continue;
            }
            self.chosen.push(combo);
            self.assign(p + 1, dead.union(combo.cards()), weight * w);
            self.chosen.pop();
        }
    }

    fn run_outs(&mut self, dead: CardSet, weight: f64) {
        let remaining: Vec<Card> = Card::all().filter(|&c| !dead.contains(c)).collect();
        let (mut win, mut tie, mut share) =
            ([0.0; MAX_PLAYERS], [0.0; MAX_PLAYERS], [0.0; MAX_PLAYERS]);
        let mut count = 0u64;
        let board = self.board;
        let chosen = &self.chosen;
        let mut full = [PLACEHOLDER; 5];
        full[..board.len()].copy_from_slice(board);
        for_each_combination(&remaining, self.missing, &mut |extra| {
            full[board.len()..].copy_from_slice(extra);
            tally(chosen, &full, &mut win, &mut tie, &mut share);
            count += 1;
        });
        for p in 0..self.chosen.len() {
            self.win[p] += weight * win[p];
            self.tie[p] += weight * tie[p];
            self.share[p] += weight * share[p];
        }
        self.total += weight * count as f64;
        self.outcomes += count;
    }
}

/// Exact equity by full enumeration.
///
/// `max_evaluations` bounds the work (an upper bound on the number of run-outs enumerated across
/// all combo assignments); above it the call fails with `UNSUPPORTED_CONFIGURATION` and the
/// caller should use [`equity_monte_carlo`]. Preflop all-in with single combos is about 1.7
/// million run-outs.
pub fn equity_exact(
    ranges: &[Range],
    board: &[Card],
    max_evaluations: u64,
) -> Result<EquityResult> {
    let dead = prepare(ranges, board)?;
    let eff = effective_combos(ranges, dead)?;
    let missing = 5 - board.len();
    let free = (52 - board.len() - 2 * ranges.len()) as u64;
    let runouts = binomial(free, missing as u64);
    let assignments: u128 = eff.iter().map(|e| e.len() as u128).product();
    let work = assignments.saturating_mul(runouts);
    if work > u128::from(max_evaluations) {
        return Err(EngineError::new(
            ErrorCode::UnsupportedConfiguration,
            format!(
                "exact equity could need {work} run-outs (limit {max_evaluations}); use Monte Carlo"
            ),
        ));
    }
    let mut exact = Exact {
        eff: &eff,
        board,
        missing,
        chosen: Vec::with_capacity(ranges.len()),
        win: [0.0; MAX_PLAYERS],
        tie: [0.0; MAX_PLAYERS],
        share: [0.0; MAX_PLAYERS],
        total: 0.0,
        outcomes: 0,
    };
    exact.assign(0, dead, 1.0);
    if exact.total <= 0.0 {
        return Err(err(
            "the ranges cannot be dealt together without sharing a card",
        ));
    }
    let players = (0..ranges.len())
        .map(|p| PlayerEquity {
            equity: exact.share[p] / exact.total,
            win: exact.win[p] / exact.total,
            tie: exact.tie[p] / exact.total,
            std_error: None,
            ci95: None,
        })
        .collect();
    Ok(EquityResult {
        players,
        exact: true,
        samples: exact.outcomes,
        seed: None,
    })
}

// ---- Monte Carlo -------------------------------------------------------------------------------

struct Table {
    combos: Vec<Combo>,
    cumulative: Vec<f64>,
    total: f64,
}

impl Table {
    fn new(combos: &[(Combo, f64)]) -> Table {
        let mut cumulative = Vec::with_capacity(combos.len());
        let mut sum = 0.0;
        for &(_, w) in combos {
            sum += w;
            cumulative.push(sum);
        }
        Table {
            combos: combos.iter().map(|c| c.0).collect(),
            cumulative,
            total: sum,
        }
    }

    fn draw(&self, rng: &mut EngineRng) -> Combo {
        let u = rng.next_f64() * self.total;
        let i = self
            .cumulative
            .partition_point(|&c| c <= u)
            .min(self.combos.len() - 1);
        self.combos[i]
    }
}

/// Running mean and variance (Welford).
#[derive(Clone, Copy, Default)]
struct Welford {
    n: u64,
    mean: f64,
    m2: f64,
}

impl Welford {
    fn push(&mut self, x: f64) {
        self.n += 1;
        let d = x - self.mean;
        self.mean += d / self.n as f64;
        self.m2 += d * (x - self.mean);
    }

    fn std_error(&self) -> f64 {
        if self.n > 1 {
            (self.m2 / (self.n - 1) as f64 / self.n as f64).sqrt()
        } else {
            0.0
        }
    }
}

/// Monte Carlo equity with `samples` deals, reproducible from `seed`.
///
/// A deal draws one combo per player by weight, redraws on a card conflict (which conditions on
/// distinct cards, as the exact method does), then draws the missing board cards uniformly.
pub fn equity_monte_carlo(
    ranges: &[Range],
    board: &[Card],
    samples: u64,
    seed: u64,
) -> Result<EquityResult> {
    if samples == 0 {
        return Err(err("samples must be positive"));
    }
    let board_dead = prepare(ranges, board)?;
    let eff = effective_combos(ranges, board_dead)?;
    let tables: Vec<Table> = eff.iter().map(|e| Table::new(e)).collect();
    let n = ranges.len();
    let missing = 5 - board.len();
    let mut rng = EngineRng::stream(seed, "equity");

    let mut stats = [Welford::default(); MAX_PLAYERS];
    let (mut wins, mut ties) = ([0.0f64; MAX_PLAYERS], [0.0f64; MAX_PLAYERS]);
    let mut pool: Vec<Card> = Vec::with_capacity(52);
    let mut chosen: Vec<Combo> = Vec::with_capacity(n);
    let mut full = [PLACEHOLDER; 5];
    full[..board.len()].copy_from_slice(board);

    let (mut done, mut rejected) = (0u64, 0u32);
    while done < samples {
        chosen.clear();
        let mut dead = board_dead;
        let mut ok = true;
        for table in &tables {
            let combo = table.draw(&mut rng);
            if combo.conflicts_with(dead) {
                ok = false;
                break;
            }
            dead = dead.union(combo.cards());
            chosen.push(combo);
        }
        if !ok {
            rejected += 1;
            if rejected > MAX_REJECTIONS {
                return Err(err(
                    "the ranges cannot be dealt together without sharing a card",
                ));
            }
            continue;
        }
        rejected = 0;

        pool.clear();
        pool.extend(Card::all().filter(|&c| !dead.contains(c)));
        for i in 0..missing {
            let j = i + rng.below((pool.len() - i) as u64) as usize;
            pool.swap(i, j);
            full[board.len() + i] = pool[i];
        }

        let (mut win, mut tie, mut share) =
            ([0.0; MAX_PLAYERS], [0.0; MAX_PLAYERS], [0.0; MAX_PLAYERS]);
        tally(&chosen, &full, &mut win, &mut tie, &mut share);
        for p in 0..n {
            stats[p].push(share[p]);
            wins[p] += win[p];
            ties[p] += tie[p];
        }
        done += 1;
    }

    let total = samples as f64;
    let players = (0..n)
        .map(|p| {
            let se = stats[p].std_error();
            let mean = stats[p].mean;
            PlayerEquity {
                equity: mean,
                win: wins[p] / total,
                tie: ties[p] / total,
                std_error: Some(se),
                ci95: Some(((mean - 1.96 * se).max(0.0), (mean + 1.96 * se).min(1.0))),
            }
        })
        .collect();
    Ok(EquityResult {
        players,
        exact: false,
        samples,
        seed: Some(seed),
    })
}
