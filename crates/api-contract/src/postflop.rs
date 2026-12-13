//! Typed postflop configuration of a `solve` request. With `"dry_run": true` the tree is only
//! examined.
//!
//! Stricter than the preflop types: an unknown field is refused, and a field that may be `null`
//! must still be written. A configuration is hashed and cached, so nothing in it may be ignored.
//! Money is in big blinds.

use crate::{Request, SizeSpec};
use engine_core::{EngineError, Result};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// A nullable field that has to be present.
fn stated<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// Rake of a postflop spot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopRake {
    /// Percent of the pot, 0 to 100.
    pub percent: f64,
    /// Largest rake; `null` means uncapped.
    #[serde(deserialize_with = "stated")]
    pub cap: Option<f64>,
    /// Accepted for symmetry with preflop; a postflop spot has already seen the flop.
    #[serde(default)]
    pub no_flop_no_drop: Option<bool>,
}

/// The `game` object of a postflop spot. Give `effective_stack`, `spr` or both (they must agree).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopGame {
    /// `NLHE`.
    pub variant: String,
    /// `cash`.
    pub format: String,
    /// Players in the hand; only 2 is supported.
    pub players: u8,
    /// Pot at the start of the spot.
    pub pot: f64,
    /// Stack behind at the start of the spot.
    #[serde(default)]
    pub effective_stack: Option<f64>,
    /// Stack behind divided by the pot.
    #[serde(default)]
    pub spr: Option<f64>,
    /// Rake.
    pub rake: PostflopRake,
}

/// Sizes and limits of one player on one street.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopBetting {
    /// Size options by raise depth.
    pub sizes: Vec<Vec<SizeSpec>>,
    /// No bets or raises once this many have been made.
    pub max_aggressions: u32,
    /// Always offer all-in.
    pub always_all_in: bool,
    /// A bet using this fraction of the stack becomes all-in; `null` disables it.
    #[serde(deserialize_with = "stated")]
    pub all_in_stack_fraction: Option<f64>,
}

/// Betting of one street.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopStreet {
    /// Out of position.
    pub oop: PostflopBetting,
    /// In position.
    pub ip: PostflopBetting,
    /// May OOP lead into the previous aggressor.
    pub allow_donk: bool,
    /// Merge sizes closer than this fraction; `null` disables it.
    #[serde(deserialize_with = "stated")]
    pub merge_tolerance: Option<f64>,
    /// Add all-in at or below this stack-to-pot ratio; `null` disables it.
    #[serde(deserialize_with = "stated")]
    pub all_in_below_spr: Option<f64>,
}

/// Most strategy buckets per street; an absent street is not abstracted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardBuckets {
    /// On the flop.
    #[serde(default)]
    pub flop: Option<usize>,
    /// On the turn.
    #[serde(default)]
    pub turn: Option<usize>,
    /// On the river.
    #[serde(default)]
    pub river: Option<usize>,
}

/// One decision node to report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRequest {
    /// Steps from the start: `"check"`, `"fold"`, `"call"`, `"bet:6.5"`, `"raise:20"` (total on
    /// the street, in bb) and `"deal:Ah"`.
    pub path: Vec<String>,
    /// Also report the value of each action.
    #[serde(default)]
    pub ev: bool,
}

/// What to vary. Exactly one of the two fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchSpec {
    /// Solve the same setup on several boards (`configuration.board` must then be empty).
    #[serde(default)]
    pub boards: Option<BoardSet>,
    /// Vary one parameter on the given board.
    #[serde(default)]
    pub sweep: Option<Sweep>,
}

/// Boards to solve: an explicit `list`, or `count` distinct boards drawn with `seed`, optionally
/// restricted to a texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSet {
    /// Explicit boards.
    #[serde(default)]
    pub list: Option<Vec<Vec<String>>>,
    /// Number of boards to draw.
    #[serde(default)]
    pub count: Option<usize>,
    /// Seed of the draw.
    #[serde(default)]
    pub seed: Option<u64>,
    /// Suit texture of the flop: `rainbow`, `two_tone` or `monotone`.
    #[serde(default)]
    pub suits: Option<String>,
    /// Whether the flop is paired.
    #[serde(default)]
    pub paired: Option<bool>,
}

/// One parameter and its values. Exactly one of the fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// Effective stacks in bb.
    #[serde(default)]
    pub effective_stack: Option<Vec<f64>>,
    /// Rake percentages.
    #[serde(default)]
    pub rake_percent: Option<Vec<f64>>,
    /// Bet size sets: each entry replaces `configuration.streets`.
    #[serde(default)]
    pub streets: Option<Vec<Vec<PostflopStreet>>>,
}

/// Starting ranges as `spec -> weight`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopRanges {
    /// Out of position.
    pub oop: BTreeMap<String, f64>,
    /// In position.
    pub ip: BTreeMap<String, f64>,
}

/// The `configuration` object of a postflop spot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostflopConfiguration {
    /// Only examine the tree: validate, hash and size it.
    #[serde(default)]
    pub dry_run: bool,
    /// Most iterations to run; required to solve.
    #[serde(default)]
    pub iterations: Option<u64>,
    /// Iterations between measurements; a tenth of `iterations` when absent.
    #[serde(default)]
    pub batch_size: Option<u64>,
    /// Stop, and report `converged`, at this exploitability as a percentage of the pot.
    #[serde(default)]
    pub target_exploitability_percent_pot: Option<f64>,
    /// Required to solve; recorded in the result (the solver itself draws nothing).
    #[serde(default)]
    pub seed: Option<u64>,
    /// `cfr`, `cfr_plus` or `dcfr`; `dcfr` when absent.
    #[serde(default)]
    pub algorithm: Option<String>,
    /// `single` (`f32`, the default) or `compact` (16 bits, about half the memory).
    #[serde(default)]
    pub precision: Option<String>,
    /// Most threads to use; all cores when absent. It never changes a result.
    #[serde(default)]
    pub threads: Option<usize>,
    /// Card abstraction; every hand is kept apart when absent.
    #[serde(default)]
    pub card_buckets: Option<CardBuckets>,
    /// Decision nodes to report; every decision of the starting street when absent.
    #[serde(default)]
    pub nodes: Option<Vec<NodeRequest>>,
    /// Solve a set of boards or a sweep of one parameter instead of one spot.
    #[serde(default)]
    pub batch: Option<BatchSpec>,
    /// `flop`, `turn` or `river`.
    pub street: String,
    /// Board cards.
    pub board: Vec<String>,
    /// Table position of the out-of-position player.
    pub oop_position: String,
    /// Table position of the in-position player.
    pub ip_position: String,
    /// `"oop"`, `"ip"` or `null`: who bet or raised last before the spot.
    #[serde(deserialize_with = "stated")]
    pub previous_aggressor: Option<String>,
    /// One entry per street from `street` to the river.
    pub streets: Vec<PostflopStreet>,
    /// Starting ranges.
    pub ranges: PostflopRanges,
    /// Largest betting tree to build.
    pub max_nodes: usize,
    /// Refuse (`INSUFFICIENT_MEMORY`) when the solve would need more than this.
    pub memory_budget_mb: u64,
}

fn parse<T: serde::de::DeserializeOwned>(
    value: Option<&serde_json::Value>,
    what: &str,
) -> Result<T> {
    let value = value.ok_or_else(|| EngineError::invalid_request(format!("{what} is missing")))?;
    serde_json::from_value(value.clone())
        .map_err(|e| EngineError::invalid_request(format!("invalid {what}: {e}")))
}

/// Type the `game` and `configuration` of a postflop request.
pub fn parse_postflop(request: &Request) -> Result<(PostflopGame, PostflopConfiguration)> {
    Ok((
        parse(request.game.as_ref(), "game")?,
        parse(request.configuration.as_ref(), "configuration")?,
    ))
}
