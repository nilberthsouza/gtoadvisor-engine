//! The `solve` operation for heads-up preflop requests.
//!
//! Flow: type the request, check what is supported, convert to engine types, build the tree,
//! estimate the class equities, run the vectorised CFR in batches, then report the strategy of
//! every decision node. Everything is deterministic given the request, except the wall time.
//!
//! Messages are collected and returned together, in order: `accepted`, one `progress` per batch,
//! then `result`. Streaming them as they happen belongs to the job lifecycle (M09).

use api_contract::{
    parse_solve, BettingSpec, Convergence, ConvergenceStatus, GameSpec, Message, Metadata, Request,
    SizeSpec, SolveConfiguration,
};
use betting_model::{BettingConfig, RakeConfig, SizeSpec as ModelSize};
use cards::{HandClass, NUM_CLASSES};
use cfr::Variant;
use engine_core::{EngineError, ErrorCode, Result};
use game_tree::{build_preflop_tree, GameTree, Node, NodeId, PreflopConfig, TerminalKind};
use poker_core::{bb_to_chips, chips_to_bb, Action, CHIPS_PER_BB};
use preflop_solver::{EquityMatrix, Matchups, PreflopSolver, PreflopStrategy};
use ranges::Range;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Instant;

/// Trees larger than this are refused, so a request cannot exhaust memory.
const MAX_NODES: usize = 100_000;
const ALGORITHM_VERSION: &str = "preflop-vectorised-cfr/1";
const LEAF_MODEL: &str = "equity_realisation";

fn unsupported(message: impl Into<String>) -> EngineError {
    EngineError::new(ErrorCode::UnsupportedConfiguration, message)
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::invalid_request(message)
}

fn required<T>(value: Option<T>, name: &str) -> Result<T> {
    value.ok_or_else(|| invalid(format!("{name} is required for a preflop solve")))
}

/// FNV-1a, to give a request a stable id without a hashing dependency.
pub(crate) fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Everything the solver needs, converted and checked.
struct Plan {
    tree: GameTree,
    weights: [Vec<f64>; 2],
    variant: Variant,
    algorithm: String,
    equity_samples: u64,
}

fn variant_of(name: &str) -> Result<Variant> {
    match name {
        "cfr" => Ok(Variant::Cfr),
        "cfr_plus" => Ok(Variant::CfrPlus),
        "dcfr" => Ok(Variant::dcfr()),
        other => Err(invalid(format!(
            "unknown algorithm {other:?} (cfr, cfr_plus or dcfr)"
        ))),
    }
}

pub(crate) fn model_size(spec: &SizeSpec) -> Result<ModelSize> {
    Ok(match *spec {
        SizeSpec::PotFraction(f) => ModelSize::PotFraction(f),
        SizeSpec::Multiple(m) => ModelSize::Multiple(m),
        SizeSpec::Absolute(bb) => ModelSize::Absolute(bb_to_chips(bb)?),
        SizeSpec::AllIn => ModelSize::AllIn,
    })
}

fn betting_config(spec: &BettingSpec) -> Result<BettingConfig> {
    let sizes = spec
        .sizes
        .iter()
        .map(|level| level.iter().map(model_size).collect::<Result<Vec<_>>>())
        .collect::<Result<Vec<_>>>()?;
    let config = BettingConfig {
        sizes,
        max_aggressions: spec.max_aggressions,
        always_all_in: spec.always_all_in,
        all_in_stack_fraction: spec.all_in_stack_fraction,
        allow_open_limp: spec.allow_open_limp,
    };
    config.validate()?;
    Ok(config)
}

/// Weight of each of the 169 classes. A class is one weight, so the combos of a class must agree.
fn class_weights(position: &str, entries: &BTreeMap<String, f64>) -> Result<Vec<f64>> {
    let range = Range::from_weights(entries.iter().map(|(spec, w)| (spec.as_str(), *w)))
        .map_err(|e| invalid(format!("range of {position}: {}", e.message)))?;
    let mut weights = vec![0.0; NUM_CLASSES];
    for (index, slot) in weights.iter_mut().enumerate() {
        let Some(class) = HandClass::from_index(index) else {
            continue;
        };
        let combos = class.combos();
        let first = combos.first().map_or(0.0, |c| range.weight(*c));
        if combos
            .iter()
            .any(|c| (range.weight(*c) - first).abs() > 1e-12)
        {
            return Err(unsupported(format!(
                "range of {position}: {class} has combos with different weights; the preflop \
                 solver works on whole hand classes (issue 58)"
            )));
        }
        *slot = first;
    }
    Ok(weights)
}

fn plan(game: &GameSpec, config: &SolveConfiguration) -> Result<Plan> {
    if game.variant != "NLHE" {
        return Err(unsupported(format!(
            "variant {} is not supported",
            game.variant
        )));
    }
    if game.format != "cash" {
        return Err(unsupported(format!(
            "format {} is not supported",
            game.format
        )));
    }
    if game.players != 2 {
        return Err(unsupported(
            "only heads-up (2 players) can be solved; no equilibrium guarantee beyond that (issue 56)",
        ));
    }
    if config.street != "preflop" {
        return Err(unsupported(format!("unknown street {:?}", config.street)));
    }
    if !config.board.is_empty() {
        return Err(invalid("a preflop solve has no board"));
    }
    if config.iterations == 0 {
        return Err(invalid("iterations must be at least 1"));
    }
    let rake = match &game.rake {
        None => RakeConfig::none(),
        Some(r) => {
            if r.no_flop_no_drop.is_none() {
                return Err(invalid("rake.no_flop_no_drop must be stated"));
            }
            if r.percent > 0.0 && r.cap != Some(0.0) {
                return Err(unsupported(
                    "rake makes the game general-sum and is not solved yet (issue 55)",
                ));
            }
            RakeConfig::none()
        }
    };
    let leaf = required(config.leaf_model.as_ref(), "configuration.leaf_model")?;
    if leaf.name != LEAF_MODEL {
        return Err(unsupported(format!(
            "leaf_model {} is not supported",
            leaf.name
        )));
    }
    if leaf.realisation != [1.0, 1.0] {
        return Err(unsupported(
            "only realisation [1, 1] is supported; other factors make the game general-sum (issue 54)",
        ));
    }
    let algorithm = required(config.algorithm.clone(), "configuration.algorithm")?;
    let variant = variant_of(&algorithm)?;
    let equity_samples = required(config.equity_samples, "configuration.equity_samples")?;
    if equity_samples == 0 {
        return Err(invalid("equity_samples must be at least 1"));
    }
    let betting = betting_config(required(config.betting.as_ref(), "configuration.betting")?)?;

    let stack = bb_to_chips(game.effective_stack)?;
    let tree = build_preflop_tree(&PreflopConfig {
        stacks: vec![stack, stack],
        small_blind: bb_to_chips(required(game.small_blind, "game.small_blind")?)?,
        big_blind: CHIPS_PER_BB,
        ante: bb_to_chips(required(game.ante, "game.ante")?)?,
        betting,
        rake,
        max_nodes: MAX_NODES,
    })?;

    let names: Vec<&str> = tree.positions.iter().map(|p| p.as_str()).collect();
    if let Some(extra) = config.ranges.keys().find(|k| !names.contains(&k.as_str())) {
        return Err(invalid(format!(
            "a range is given for {extra}, who is not at the table ({})",
            names.join(", ")
        )));
    }
    let mut weights = [Vec::new(), Vec::new()];
    for (slot, name) in weights.iter_mut().zip(&names) {
        let entries = config
            .ranges
            .get(*name)
            .ok_or_else(|| invalid(format!("the range of {name} is missing")))?;
        *slot = class_weights(name, entries)?;
    }
    Ok(Plan {
        tree,
        weights,
        variant,
        algorithm,
        equity_samples,
    })
}

fn label(action: Action) -> String {
    match action {
        Action::Fold => "fold".to_owned(),
        Action::Check => "check".to_owned(),
        Action::Call => "call".to_owned(),
        Action::Bet(c) => format!("bet:{}", chips_to_bb(c)),
        Action::Raise(c) => format!("raise:{}", chips_to_bb(c)),
    }
}

/// One entry per decision node, depth first: who acts, how the node was reached, and for every
/// class in that player's range the probability of each action.
fn strategies(tree: &GameTree, strategy: &PreflopStrategy, weights: &[Vec<f64>; 2]) -> Vec<Value> {
    fn walk(
        tree: &GameTree,
        strategy: &PreflopStrategy,
        weights: &[Vec<f64>; 2],
        id: NodeId,
        path: &mut Vec<String>,
        out: &mut Vec<Value>,
    ) {
        let Some(Node::Decision(d)) = tree.node(id) else {
            return;
        };
        let actions: Vec<String> = d.edges.iter().map(|(a, _)| label(*a)).collect();
        let mut frequencies = serde_json::Map::new();
        for (class, weight) in weights[d.player].iter().enumerate() {
            if *weight > 0.0 {
                if let Some(c) = HandClass::from_index(class) {
                    let probs: Vec<f64> = (0..actions.len())
                        .map(|a| strategy.probability(id, a, class))
                        .collect();
                    frequencies.insert(c.to_string(), json!(probs));
                }
            }
        }
        out.push(json!({
            "node": id,
            "player": tree.positions[d.player].as_str(),
            "path": path.clone(),
            "actions": actions,
            "frequencies": frequencies,
        }));
        for ((_, child), text) in d.edges.iter().zip(&actions) {
            path.push(text.clone());
            walk(tree, strategy, weights, *child, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(
        tree,
        strategy,
        weights,
        GameTree::ROOT,
        &mut Vec::new(),
        &mut out,
    );
    out
}

fn has_flop_leaf(tree: &GameTree) -> bool {
    (0..tree.len()).any(|id| {
        matches!(
            tree.node(id),
            Some(Node::Terminal(t)) if t.kind == TerminalKind::Flop
        )
    })
}

/// Run a `solve` request. `raw` is the request text, used to derive the job and solution ids.
pub fn solve(request: &Request, raw: &str) -> Result<Vec<Message>> {
    let configuration = request.configuration.as_ref();
    let street = configuration.and_then(|c| c.get("street"));
    let postflop = configuration.is_some_and(|c| c.get("dry_run").is_some())
        || street.is_some_and(|s| ["flop", "turn", "river"].iter().any(|name| s == name));
    if postflop {
        return crate::postflop::handle(request, raw);
    }
    let started = Instant::now();
    let (game, config) = parse_solve(request)?;
    let plan = plan(&game, &config)?;

    let id = fingerprint(raw);
    let job_id = format!("job-{id}");
    let mut messages = vec![Message::accepted(&job_id)];

    let matchups = Matchups::new();
    let equity = EquityMatrix::compute(plan.equity_samples, config.seed);
    let mut solver = PreflopSolver::new(
        &plan.tree,
        plan.weights.clone(),
        &matchups,
        &equity,
        plan.variant,
    )?;
    let batch = config
        .batch_size
        .unwrap_or((config.iterations / 10).max(1))
        .max(1);
    let mut done = 0;
    while done < config.iterations {
        let step = batch.min(config.iterations - done);
        solver.run(step);
        done += step;
        messages.push(Message::progress(&job_id, done, config.iterations));
    }

    let evaluation = solver.evaluation();
    let exploitability_bb = evaluation.exploitability / CHIPS_PER_BB as f64;
    let percent = evaluation.exploitability_pct_of_pot();
    let status = match config.target_exploitability_percent_pot {
        Some(target) if percent <= target => ConvergenceStatus::Converged,
        Some(_) => ConvergenceStatus::NotConverged,
        None => ConvergenceStatus::Unknown,
    };
    let mut warnings = vec![format!(
        "Class equities are Monte Carlo ({} deals per pair, largest standard error {:.4}).",
        plan.equity_samples,
        equity.max_std_error()
    )];
    if has_flop_leaf(&plan.tree) {
        warnings.push(
            "Hands that reach the flop are valued with the equity-realisation model (factor 1): \
             pot share by raw equity, no postflop play. This is not a GTO solution."
                .to_owned(),
        );
    }
    let metadata = Metadata {
        algorithm: plan.algorithm.clone(),
        algorithm_version: ALGORITHM_VERSION.to_owned(),
        iterations: solver.iterations(),
        seed: config.seed,
        computation_time_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        convergence: Convergence {
            status,
            exploitability_percent_pot: Some(percent),
            exploitability_bb: Some(exploitability_bb),
        },
        leaf_model: Some(json!({"name": LEAF_MODEL, "realisation": [1.0, 1.0]})),
        equity: Some(json!({
            "samples_per_pair": plan.equity_samples,
            "seed": config.seed,
            "max_std_error": equity.max_std_error(),
        })),
        values_bb: Some(
            evaluation
                .value
                .iter()
                .map(|v| v / CHIPS_PER_BB as f64)
                .collect(),
        ),
        coverage: None,
    };
    let strategies = strategies(&plan.tree, &solver.average_strategy(), &plan.weights);
    messages.push(Message::result(
        &job_id,
        &format!("local-{id}"),
        metadata,
        strategies,
        warnings,
    ));
    Ok(messages)
}
