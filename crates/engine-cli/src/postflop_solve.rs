//! Solving postflop spots, one or a batch.
//!
//! Messages per spot: `accepted`, one `progress` per batch of iterations with the exploitability
//! measured there, then `result`. A batch repeats this per item, tagging each message with `item`;
//! an item that fails yields an `error` and the others still run.

use crate::postflop::{canonical, spot};
use crate::solve::fingerprint;
use api_contract::{
    BatchSpec, BoardSet, Convergence, ConvergenceStatus, JobStatus, Message, Metadata, NodeRequest,
    PostflopConfiguration, PostflopGame,
};
use cards::{texture, Card, SuitTexture};
use cfr::Variant;
use engine_core::rng::EngineRng;
use engine_core::{EngineError, ErrorCode, Result};
use game_tree::estimate::{estimate_with, Estimate, Sizing};
use game_tree::{build_postflop_tree, PostflopNode, PostflopTree, Step};
use poker_core::{bb_to_chips, chips_to_bb, Action, CHIPS_PER_BB};
use postflop_solver::{
    Buckets, CfrRun, CompactSolver, Limits, NodeStrategy, PostflopSolver, Report, Stop, Storage,
};
use serde_json::{json, Map, Value};
use std::ops::ControlFlow;
use std::time::Instant;

const ALGORITHM_VERSION: &str = "postflop-vectorised-cfr/2";
/// Most items of one batch.
const MAX_ITEMS: usize = 200;

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::invalid_request(message)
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

fn label(action: Action) -> String {
    match action {
        Action::Fold => "fold".to_owned(),
        Action::Check => "check".to_owned(),
        Action::Call => "call".to_owned(),
        Action::Bet(c) => format!("bet:{}", chips_to_bb(c)),
        Action::Raise(c) => format!("raise:{}", chips_to_bb(c)),
    }
}

fn step(text: &str) -> Result<Step> {
    let bad = || invalid(format!("unknown path step {text:?}"));
    let chips =
        |amount: &str| -> Result<u64> { bb_to_chips(amount.parse::<f64>().map_err(|_| bad())?) };
    Ok(match text.split_once(':') {
        None => Step::Action(match text {
            "fold" => Action::Fold,
            "check" => Action::Check,
            "call" => Action::Call,
            _ => return Err(bad()),
        }),
        Some(("bet", amount)) => Step::Action(Action::Bet(chips(amount)?)),
        Some(("raise", amount)) => Step::Action(Action::Raise(chips(amount)?)),
        Some(("deal", card)) => Step::Deal(card.parse()?),
        Some(_) => return Err(bad()),
    })
}

/// Every decision reached before another card is dealt, depth first.
fn starting_street(tree: &PostflopTree) -> Vec<NodeRequest> {
    fn walk(tree: &PostflopTree, id: usize, path: &mut Vec<String>, out: &mut Vec<NodeRequest>) {
        let Some(PostflopNode::Decision(d)) = tree.node(id) else {
            return;
        };
        out.push(NodeRequest {
            path: path.clone(),
            ev: false,
        });
        for &(action, child) in &d.edges {
            path.push(label(action));
            walk(tree, child, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(tree, PostflopTree::ROOT, &mut Vec::new(), &mut out);
    out
}

/// How the values are stored and which hands share a strategy.
pub(crate) fn sizing(configuration: &PostflopConfiguration) -> Result<Sizing> {
    let compact = match configuration.precision.as_deref() {
        None | Some("single") => false,
        Some("compact") => true,
        Some(other) => {
            return Err(invalid(format!(
                "unknown precision {other:?} (single or compact)"
            )))
        }
    };
    let buckets = configuration
        .card_buckets
        .as_ref()
        .map_or([None; 3], |b| [b.flop, b.turn, b.river]);
    if buckets.contains(&Some(0)) {
        return Err(invalid("a street needs at least one bucket"));
    }
    Ok(Sizing { compact, buckets })
}

/// The settings of a run, checked before anything is allocated.
struct Run {
    limits: Limits,
    seed: u64,
    algorithm: String,
    variant: Variant,
}

fn run_of(configuration: &PostflopConfiguration) -> Result<Run> {
    let required = |v: Option<u64>, name: &str| {
        v.ok_or_else(|| invalid(format!("configuration.{name} is required to solve")))
    };
    let iterations = required(configuration.iterations, "iterations")?;
    if iterations == 0 || configuration.batch_size == Some(0) {
        return Err(invalid("iterations and batch_size must be at least 1"));
    }
    let target = configuration.target_exploitability_percent_pot;
    if target.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
        return Err(invalid(
            "target_exploitability_percent_pot must be positive",
        ));
    }
    let algorithm = configuration
        .algorithm
        .clone()
        .unwrap_or_else(|| "dcfr".to_owned());
    Ok(Run {
        limits: Limits {
            iterations,
            batch: configuration.batch_size.unwrap_or((iterations / 10).max(1)),
            target_percent_pot: target,
        },
        seed: required(configuration.seed, "seed")?,
        variant: variant_of(&algorithm)?,
        algorithm,
    })
}

/// What a finished run hands back to be reported.
struct Solved {
    report: Report,
    nodes: Vec<NodeStrategy>,
    boards: Vec<u64>,
}

/// Run to the limits, adding a progress message per measurement, then read the wanted nodes.
fn run_solver<S: Storage>(
    mut solver: CfrRun<S>,
    limits: Limits,
    threads: Option<usize>,
    wanted: &[(Vec<Step>, bool)],
    job_id: &str,
    messages: &mut Vec<Message>,
) -> Result<Solved> {
    if let Some(threads) = threads {
        solver.set_threads(threads);
    }
    let report = solver.solve(limits, |done, evaluation| {
        let mut message = Message::progress(job_id, done, limits.iterations);
        if let Some(progress) = message.progress.as_mut() {
            progress.exploitability_percent_pot = Some(evaluation.exploitability_pct_of_pot());
            progress.exploitability_bb = Some(evaluation.exploitability / CHIPS_PER_BB as f64);
        }
        messages.push(message);
        ControlFlow::Continue(())
    });
    let nodes = wanted
        .iter()
        .map(|(path, ev)| solver.strategy_at(path, *ev))
        .collect::<Result<Vec<_>>>()?;
    Ok(Solved {
        report,
        nodes,
        boards: solver.boards_per_street(),
    })
}

/// Solve one spot. `text` identifies it: the request, plus the item for a batch.
fn solve_spot(
    game: &PostflopGame,
    configuration: &PostflopConfiguration,
    text: &str,
) -> Result<Vec<Message>> {
    let started = Instant::now();
    let run = run_of(configuration)?;
    let (config, ranges) = spot(game, configuration)?;
    let tree = build_postflop_tree(&config)?;
    let sizing = sizing(configuration)?;
    if configuration.threads == Some(0) {
        return Err(invalid("threads must be at least 1"));
    }
    let size: Estimate = estimate_with(&tree, &ranges, &sizing)?;
    size.check_budget(configuration.memory_budget_mb.saturating_mul(1 << 20))?;

    let wanted = match &configuration.nodes {
        Some(nodes) => nodes.clone(),
        None => starting_street(&tree),
    };
    // Refuse a path that leads nowhere before spending time on the solve.
    let paths = wanted
        .iter()
        .map(|n| {
            let steps = n.path.iter().map(|s| step(s)).collect::<Result<Vec<_>>>()?;
            match tree.find(&steps).and_then(|id| tree.node(id)) {
                Some(PostflopNode::Decision(_)) => Ok(steps),
                _ => Err(invalid(format!(
                    "{:?} does not lead to a decision of this tree",
                    n.path
                ))),
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let decisions = size.decision_nodes;

    let id = fingerprint(text);
    let job_id = format!("job-{id}");
    let mut messages = vec![Message::accepted(&job_id)];
    let buckets = Buckets(sizing.buckets);
    let asked: Vec<(Vec<Step>, bool)> = paths
        .into_iter()
        .zip(&wanted)
        .map(|(steps, node)| (steps, node.ev))
        .collect();
    let solved = if sizing.compact {
        let solver = CompactSolver::with_buckets(tree, &ranges, run.variant, buckets)?;
        let threads = configuration.threads;
        run_solver(solver, run.limits, threads, &asked, &job_id, &mut messages)?
    } else {
        let solver = PostflopSolver::with_buckets(tree, &ranges, run.variant, buckets)?;
        let threads = configuration.threads;
        run_solver(solver, run.limits, threads, &asked, &job_id, &mut messages)?
    };
    let report = solved.report;

    let mut strategies = Vec::with_capacity(wanted.len());
    for (node, here) in wanted.iter().zip(&solved.nodes) {
        let position = match here.player {
            game_tree::Side::Oop => &configuration.oop_position,
            game_tree::Side::Ip => &configuration.ip_position,
        };
        let map = |rows: &[(cards::Combo, Vec<f64>)], unit: f64| -> Map<String, Value> {
            rows.iter()
                .map(|(combo, values)| {
                    let values: Vec<f64> = values.iter().map(|v| v / unit).collect();
                    (combo.to_string(), json!(values))
                })
                .collect()
        };
        let mut entry = json!({
            "player": position,
            "path": node.path,
            "board": here.board.iter().map(Card::to_string).collect::<Vec<_>>(),
            "actions": here.actions.iter().map(|&a| label(a)).collect::<Vec<_>>(),
            "frequencies": map(&here.frequencies, 1.0),
        });
        if let Some(ev) = &here.ev {
            entry["ev_bb"] = Value::Object(map(ev, CHIPS_PER_BB as f64));
        }
        strategies.push(entry);
    }

    let evaluation = report.evaluation;
    let percent = evaluation.exploitability_pct_of_pot();
    let status = match run.limits.target_percent_pot {
        Some(target) if percent <= target => ConvergenceStatus::Converged,
        Some(_) => ConvergenceStatus::NotConverged,
        None => ConvergenceStatus::Unknown,
    };
    let mut warnings = vec![format!(
        "Strategies are listed for {} node(s); the tree has {decisions} decision nodes per \
         run-out. Ask for others with configuration.nodes.",
        strategies.len()
    )];
    if config.rake.percent > 0.0 {
        warnings.push(
            "With rake the game is general-sum: CFR is not guaranteed to converge; the \
             exploitability is still measured exactly."
                .to_owned(),
        );
    }
    if sizing.buckets.iter().any(Option::is_some) {
        warnings.push(
            "Card abstraction: hands of similar strength share one strategy. The exploitability \
             is measured hand by hand against the unabstracted game."
                .to_owned(),
        );
    }
    if config.streets.iter().any(|s| s.merge_tolerance.is_some()) {
        warnings.push(
            "Bet size abstraction: sizes within merge_tolerance of a larger one were dropped. \
             The exploitability is measured on the tree that was solved, not against the dropped \
             sizes."
                .to_owned(),
        );
    }
    let coverage = json!({
        "run_outs": "full",
        "precision": if sizing.compact { "compact" } else { "single" },
        "card_buckets": sizing.buckets,
        "boards": solved.boards,
        "nodes_listed": strategies.len(),
        "decision_nodes": decisions,
    });
    let metadata = Metadata {
        algorithm: run.algorithm,
        algorithm_version: ALGORITHM_VERSION.to_owned(),
        iterations: report.iterations,
        seed: run.seed,
        computation_time_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        convergence: Convergence {
            status,
            exploitability_percent_pot: Some(percent),
            exploitability_bb: Some(evaluation.exploitability / CHIPS_PER_BB as f64),
        },
        leaf_model: None,
        equity: None,
        values_bb: Some(
            evaluation
                .value
                .iter()
                .map(|v| v / CHIPS_PER_BB as f64)
                .collect(),
        ),
        coverage: Some(coverage),
    };
    let mut result = Message::result(
        &job_id,
        &format!(
            "local-{}",
            fingerprint(&format!("{}|{text}", canonical(&config, &ranges)))
        ),
        metadata,
        strategies,
        warnings,
    );
    if report.stop == Stop::Interrupted {
        result.status = Some(JobStatus::Partial);
    }
    messages.push(result);
    Ok(messages)
}

pub(crate) fn single(
    game: &PostflopGame,
    configuration: &PostflopConfiguration,
    raw: &str,
) -> Result<Vec<Message>> {
    solve_spot(game, configuration, raw)
}

fn suits_name(suits: SuitTexture) -> &'static str {
    match suits {
        SuitTexture::Rainbow => "rainbow",
        SuitTexture::TwoTone => "two_tone",
        SuitTexture::Monotone => "monotone",
    }
}

/// The boards of a set, as card names.
fn boards(set: &BoardSet, street: &str) -> Result<Vec<Vec<String>>> {
    let length = match street {
        "flop" => 3,
        "turn" => 4,
        "river" => 5,
        other => return Err(invalid(format!("unknown postflop street {other:?}"))),
    };
    let drawn = set.count.is_some() || set.seed.is_some();
    if let Some(list) = &set.list {
        if drawn || set.suits.is_some() || set.paired.is_some() {
            return Err(invalid("boards takes a list or a draw, not both"));
        }
        if list.is_empty() || list.len() > MAX_ITEMS {
            return Err(invalid(format!("list 1 to {MAX_ITEMS} boards")));
        }
        return Ok(list.clone());
    }
    let (Some(count), Some(seed)) = (set.count, set.seed) else {
        return Err(invalid("a board draw needs count and seed"));
    };
    if count == 0 || count > MAX_ITEMS {
        return Err(invalid(format!("count is 1 to {MAX_ITEMS}")));
    }
    if set
        .suits
        .as_deref()
        .is_some_and(|s| !["rainbow", "two_tone", "monotone"].contains(&s))
    {
        return Err(invalid("suits is rainbow, two_tone or monotone"));
    }
    let mut rng = EngineRng::new(seed);
    let mut deck: Vec<Card> = Card::all().collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    // Rejection sampling; the rarest texture (paired flop) is several percent of draws.
    for _ in 0..100_000 {
        if out.len() == count {
            break;
        }
        rng.shuffle(&mut deck);
        let mut board = deck[..length].to_vec();
        // The flop is unordered; turn and river keep their place.
        board[..3].sort_unstable();
        let found = texture(&board[..3])?;
        if set
            .suits
            .as_deref()
            .is_some_and(|s| s != suits_name(found.suits))
            || set.paired.is_some_and(|p| p != found.paired)
        {
            continue;
        }
        let names: Vec<String> = board.iter().map(Card::to_string).collect();
        if seen.insert(names.clone()) {
            out.push(names);
        }
    }
    if out.len() < count {
        return Err(invalid("there are not that many boards of that texture"));
    }
    Ok(out)
}

/// The spots of a batch, each with what distinguishes it.
fn items(
    game: &PostflopGame,
    configuration: &PostflopConfiguration,
    spec: &BatchSpec,
) -> Result<Vec<(PostflopGame, PostflopConfiguration, Value)>> {
    let mut base = configuration.clone();
    base.batch = None;
    let item =
        |game: PostflopGame, config: PostflopConfiguration, what: Value| (game, config, what);
    match (&spec.boards, &spec.sweep) {
        (Some(set), None) => {
            if !configuration.board.is_empty() {
                return Err(invalid(
                    "with batch.boards, leave configuration.board empty",
                ));
            }
            Ok(boards(set, &configuration.street)?
                .into_iter()
                .map(|board| {
                    let what = json!({ "board": board });
                    let mut config = base.clone();
                    config.board = board;
                    item(game.clone(), config, what)
                })
                .collect())
        }
        (None, Some(sweep)) => {
            let given = [
                sweep.effective_stack.is_some(),
                sweep.rake_percent.is_some(),
                sweep.streets.is_some(),
            ];
            if given.iter().filter(|g| **g).count() != 1 {
                return Err(invalid("sweep exactly one parameter"));
            }
            let mut out = Vec::new();
            for &stack in sweep.effective_stack.iter().flatten() {
                let mut varied = game.clone();
                varied.effective_stack = Some(stack);
                varied.spr = None;
                let what = json!({"parameter": "effective_stack", "value": stack});
                out.push(item(varied, base.clone(), what));
            }
            for &percent in sweep.rake_percent.iter().flatten() {
                let mut varied = game.clone();
                varied.rake.percent = percent;
                let what = json!({"parameter": "rake_percent", "value": percent});
                out.push(item(varied, base.clone(), what));
            }
            for (i, streets) in sweep.streets.iter().flatten().enumerate() {
                let mut config = base.clone();
                config.streets = streets.clone();
                let what = json!({"parameter": "streets", "value": i});
                out.push(item(game.clone(), config, what));
            }
            if out.is_empty() || out.len() > MAX_ITEMS {
                return Err(invalid(format!("sweep 1 to {MAX_ITEMS} values")));
            }
            Ok(out)
        }
        _ => Err(invalid("batch takes boards or sweep")),
    }
}

pub(crate) fn batch(
    game: &PostflopGame,
    configuration: &PostflopConfiguration,
    raw: &str,
) -> Result<Vec<Message>> {
    let spec = configuration
        .batch
        .as_ref()
        .ok_or_else(|| EngineError::internal("batch without batch"))?;
    // Mistakes common to every item fail the request once.
    run_of(configuration)?;
    let items = items(game, configuration, spec)?;
    let total = items.len();
    let mut messages = Vec::new();
    let mut failure: Option<EngineError> = None;
    let mut solved = 0;
    for (index, (game, config, mut what)) in items.into_iter().enumerate() {
        what["index"] = json!(index);
        what["total"] = json!(total);
        let produced = match solve_spot(&game, &config, &format!("{raw}|item {index}")) {
            Ok(produced) => {
                solved += 1;
                produced
            }
            Err(error) => {
                let message = Message::error(&error);
                failure.get_or_insert(error);
                vec![message]
            }
        };
        messages.extend(produced.into_iter().map(|mut message| {
            message.item = Some(what.clone());
            message
        }));
    }
    match failure {
        // Nothing worked: report it as the request failing.
        Some(error) if solved == 0 => Err(EngineError::new(
            if error.code == ErrorCode::Internal {
                ErrorCode::Internal
            } else {
                error.code
            },
            format!("every item of the batch failed; first: {}", error.message),
        )),
        _ => Ok(messages),
    }
}
