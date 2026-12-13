//! Typed postflop configuration, as sent in a `solve` request with `"dry_run": true`.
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
    /// Must be `true`: only the tree is examined, solving is a later milestone.
    pub dry_run: bool,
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

/// Type the `game` and `configuration` of a postflop dry run.
pub fn parse_postflop(request: &Request) -> Result<(PostflopGame, PostflopConfiguration)> {
    Ok((
        parse(request.game.as_ref(), "game")?,
        parse(request.configuration.as_ref(), "configuration")?,
    ))
}
