//! Typed `solve` request: the `game` and `configuration` objects of contract 1.x.
//!
//! Only shape is checked here (types, required fields). Whether a combination is supported, and
//! the conversion to engine types, belong to the engine crates, so this crate stays free of them.
//! Unknown fields are ignored: minor versions only add optional fields.
//!
//! Money is in big blinds, with at most three decimals. Nothing is defaulted: a field the solver
//! needs is either required here or reported as missing by the caller.

use crate::Request;
use engine_core::{EngineError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The `game` object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameSpec {
    /// `NLHE`.
    pub variant: String,
    /// `cash`, `mtt` or `spin`.
    pub format: String,
    /// Players at the table, 2 to 9.
    pub players: u8,
    /// Starting stack of every player, in bb.
    pub effective_stack: f64,
    /// Pot at the start of `street` for postflop requests, in bb.
    #[serde(default)]
    pub pot: Option<f64>,
    /// Small blind in bb (the big blind is 1 bb by definition). Required for preflop.
    #[serde(default)]
    pub small_blind: Option<f64>,
    /// Ante every player posts, in bb. Required for preflop (0 for none).
    #[serde(default)]
    pub ante: Option<f64>,
    /// Rake.
    #[serde(default)]
    pub rake: Option<RakeSpec>,
}

/// Rake: percent of the pot, an optional cap in bb and the no-flop-no-drop flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RakeSpec {
    /// Percent of the pot, 0 to 100.
    pub percent: f64,
    /// Largest rake in bb; absent means uncapped.
    #[serde(default)]
    pub cap: Option<f64>,
    /// Take nothing from hands that end before the flop. Must be stated whenever there is rake.
    #[serde(default)]
    pub no_flop_no_drop: Option<bool>,
}

/// One bet or raise size, always a "raise to" total once resolved.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeSpec {
    /// Fraction of the pot after calling: `{"pot_fraction": 0.75}`.
    PotFraction(f64),
    /// Multiple of the current bet, or of the big blind when nothing has been bet:
    /// `{"multiple": 2.5}`.
    Multiple(f64),
    /// A fixed total in bb: `{"absolute": 3}`.
    Absolute(f64),
    /// All the player's chips: `"all_in"`.
    AllIn,
}

/// The betting structure (`configuration.betting`). Every field is required.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BettingSpec {
    /// Size options by aggression depth; the last entry covers every deeper level.
    pub sizes: Vec<Vec<SizeSpec>>,
    /// No bets or raises once this many have been made (at least 1).
    pub max_aggressions: u32,
    /// Always offer all-in as an extra option whenever raising is possible.
    pub always_all_in: bool,
    /// A bet using at least this fraction of the stack becomes all-in; `null` disables it.
    pub all_in_stack_fraction: Option<f64>,
    /// May a player facing only the blinds call.
    pub allow_open_limp: bool,
}

/// How leaves that continue to the flop are valued (`configuration.leaf_model`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeafModelSpec {
    /// `equity_realisation`.
    pub name: String,
    /// Equity realisation factor per player, in tree order. Only `[1, 1]` is supported.
    pub realisation: Vec<f64>,
}

/// The `configuration` object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolveConfiguration {
    /// `preflop`, `flop`, `turn` or `river`.
    pub street: String,
    /// Board cards; empty preflop.
    #[serde(default)]
    pub board: Vec<String>,
    /// Iterations to run.
    pub iterations: u64,
    /// Iterations between progress messages; reporting only, it never changes the result.
    #[serde(default)]
    pub batch_size: Option<u64>,
    /// Stop reporting `converged` only at or below this exploitability, in percent of the pot.
    #[serde(default)]
    pub target_exploitability_percent_pot: Option<f64>,
    /// Seed of every random draw.
    pub seed: u64,
    /// Position name, then hand class, then weight in `[0, 1]`.
    pub ranges: BTreeMap<String, BTreeMap<String, f64>>,
    /// `cfr`, `cfr_plus` or `dcfr`. Required for preflop.
    #[serde(default)]
    pub algorithm: Option<String>,
    /// Monte Carlo deals per pair of hand classes. Required for preflop.
    #[serde(default)]
    pub equity_samples: Option<u64>,
    /// Betting structure. Required for preflop.
    #[serde(default)]
    pub betting: Option<BettingSpec>,
    /// Flop-leaf valuation. Required for preflop.
    #[serde(default)]
    pub leaf_model: Option<LeafModelSpec>,
}

fn parse<T: serde::de::DeserializeOwned>(
    value: Option<&serde_json::Value>,
    what: &str,
) -> Result<T> {
    let value = value.ok_or_else(|| EngineError::invalid_request(format!("{what} is missing")))?;
    serde_json::from_value(value.clone())
        .map_err(|e| EngineError::invalid_request(format!("invalid {what}: {e}")))
}

/// Type the `game` and `configuration` of a `solve` request.
pub fn parse_solve(request: &Request) -> Result<(GameSpec, SolveConfiguration)> {
    Ok((
        parse(request.game.as_ref(), "game")?,
        parse(request.configuration.as_ref(), "configuration")?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::ErrorCode;
    use serde_json::json;

    fn request(game: serde_json::Value, configuration: serde_json::Value) -> Request {
        let text = json!({
            "schema_version": "1.0", "operation": "solve",
            "game": game, "configuration": configuration
        })
        .to_string();
        Request::parse(&text).unwrap()
    }

    #[test]
    fn the_postflop_example_shape_still_types() {
        let r = request(
            json!({"variant":"NLHE","format":"cash","players":2,"effective_stack":100,"pot":6}),
            json!({"street":"flop","board":["As","Kd","7h"],"iterations":10,"seed":1,
                   "ranges":{"BB":{"AKs":1},"BTN":{"AA":1}},
                   "bet_sizes":{"flop":[0.33]}}),
        );
        let (game, config) = parse_solve(&r).unwrap();
        assert_eq!(game.pot, Some(6.0));
        assert_eq!(config.board.len(), 3);
        assert!(config.betting.is_none() && config.algorithm.is_none());
    }

    #[test]
    fn betting_sizes_use_tagged_objects() {
        let spec: BettingSpec = serde_json::from_value(json!({
            "sizes": [[{"multiple": 2.5}, {"pot_fraction": 0.5}, {"absolute": 3}, "all_in"]],
            "max_aggressions": 4, "always_all_in": false,
            "all_in_stack_fraction": null, "allow_open_limp": true
        }))
        .unwrap();
        assert_eq!(
            spec.sizes[0],
            vec![
                SizeSpec::Multiple(2.5),
                SizeSpec::PotFraction(0.5),
                SizeSpec::Absolute(3.0),
                SizeSpec::AllIn
            ]
        );
        assert_eq!(spec.all_in_stack_fraction, None);
    }

    #[test]
    fn betting_has_no_hidden_defaults() {
        let missing = json!({"sizes": [["all_in"]], "max_aggressions": 4});
        assert!(serde_json::from_value::<BettingSpec>(missing).is_err());
    }

    #[test]
    fn missing_or_mistyped_parts_are_invalid_requests() {
        let r = request(json!({"players": "two"}), json!({}));
        assert_eq!(parse_solve(&r).unwrap_err().code, ErrorCode::InvalidRequest);
        let r = request(
            json!({"variant":"NLHE","format":"cash","players":2,"effective_stack":10}),
            json!({"street":"preflop","iterations":-3,"seed":1,"ranges":{}}),
        );
        assert_eq!(parse_solve(&r).unwrap_err().code, ErrorCode::InvalidRequest);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let r = request(
            json!({"variant":"NLHE","format":"cash","players":2,"effective_stack":10,"future":1}),
            json!({"street":"preflop","iterations":1,"seed":0,"ranges":{},"future":[1]}),
        );
        assert!(parse_solve(&r).is_ok());
    }
}
