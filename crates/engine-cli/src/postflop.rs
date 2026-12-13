//! The `solve` operation for heads-up postflop requests: a dry run (validate, hash and size a
//! spot), a solve, or a batch of solves. Also expands presets into explicit configurations.

use crate::solve::{fingerprint, model_size};
use api_contract::{
    parse_postflop, Message, PostflopBetting, PostflopConfiguration, PostflopGame, PostflopStreet,
    Request, SizeSpec,
};
use betting_model::{BettingConfig, RakeConfig, SizeSpec as ModelSize};
use cards::{texture, Card, SuitTexture};
use engine_core::{EngineError, ErrorCode, Result};
use game_tree::presets::{PotType, SizingProfile};
use game_tree::{
    build_postflop_tree, estimate, PostflopConfig, Seat, Side, SpotRanges, StreetBetting,
};
use poker_core::{bb_to_chips, chips_to_bb, Position, Street, CHIPS_PER_BB};
use ranges::Range;
use serde_json::{json, Value};

/// Version of the canonical form; bump it when the meaning of a field changes.
const CANONICAL_VERSION: u32 = 1;

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::invalid_request(message)
}

fn unsupported(message: impl Into<String>) -> EngineError {
    EngineError::new(ErrorCode::UnsupportedConfiguration, message)
}

fn side(name: &str) -> Result<Side> {
    match name {
        "oop" => Ok(Side::Oop),
        "ip" => Ok(Side::Ip),
        other => Err(invalid(format!(
            "previous_aggressor {other:?}: use \"oop\", \"ip\" or null"
        ))),
    }
}

fn betting(spec: &PostflopBetting) -> Result<BettingConfig> {
    Ok(BettingConfig {
        sizes: spec
            .sizes
            .iter()
            .map(|level| level.iter().map(model_size).collect())
            .collect::<Result<_>>()?,
        max_aggressions: spec.max_aggressions,
        always_all_in: spec.always_all_in,
        all_in_stack_fraction: spec.all_in_stack_fraction,
        allow_open_limp: false,
    })
}

fn stack(game: &PostflopGame, pot: u64) -> Result<u64> {
    let from_spr = game
        .spr
        .map(|spr| game_tree::presets::stack_for_spr(pot, spr))
        .transpose()?;
    let stated = game.effective_stack.map(bb_to_chips).transpose()?;
    match (stated, from_spr) {
        (Some(a), Some(b)) if a != b => Err(invalid(format!(
            "effective_stack and spr disagree: {} bb against {} bb",
            chips_to_bb(a),
            chips_to_bb(b)
        ))),
        (Some(a), _) => Ok(a),
        (None, Some(b)) => Ok(b),
        (None, None) => Err(invalid("give effective_stack or spr")),
    }
}

pub(crate) fn spot(
    game: &PostflopGame,
    config: &PostflopConfiguration,
) -> Result<(PostflopConfig, SpotRanges)> {
    if game.variant != "NLHE" || game.format != "cash" {
        return Err(unsupported("only NLHE cash is supported"));
    }
    if game.players != 2 {
        return Err(unsupported(format!(
            "only heads-up postflop spots are supported, got {} players",
            game.players
        )));
    }
    let street = match config.street.as_str() {
        "flop" => Street::Flop,
        "turn" => Street::Turn,
        "river" => Street::River,
        other => return Err(invalid(format!("unknown postflop street {other:?}"))),
    };
    let board: Vec<Card> = config
        .board
        .iter()
        .map(|c| c.parse())
        .collect::<Result<_>>()?;
    let pot = bb_to_chips(game.pot)?;
    let stack = stack(game, pot)?;
    let seat = |position: &str| -> Result<Seat> {
        Ok(Seat {
            position: position.parse::<Position>()?,
            stack,
        })
    };
    let streets = config
        .streets
        .iter()
        .map(|s| {
            Ok(StreetBetting {
                oop: betting(&s.oop)?,
                ip: betting(&s.ip)?,
                allow_donk: s.allow_donk,
                merge_tolerance: s.merge_tolerance,
                all_in_below_spr: s.all_in_below_spr,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let range = |weights: &std::collections::BTreeMap<String, f64>| {
        Range::from_weights(weights.iter().map(|(spec, w)| (spec.as_str(), *w)))
    };
    let ranges = SpotRanges::new(
        &range(&config.ranges.oop)?,
        &range(&config.ranges.ip)?,
        &board,
    )?;
    let tree = PostflopConfig {
        street,
        board,
        pot,
        big_blind: CHIPS_PER_BB,
        oop: seat(&config.oop_position)?,
        ip: seat(&config.ip_position)?,
        previous_aggressor: config.previous_aggressor.as_deref().map(side).transpose()?,
        streets,
        rake: RakeConfig {
            percent: game.rake.percent,
            cap: game.rake.cap.map(bb_to_chips).transpose()?,
            no_flop_no_drop: false,
        },
        max_nodes: config.max_nodes,
    };
    Ok((tree, ranges))
}

fn canonical_betting(config: &BettingConfig) -> Value {
    let mut levels: Vec<Vec<String>> = config
        .sizes
        .iter()
        .map(|level| {
            let mut sizes: Vec<String> = level
                .iter()
                .map(|size| match *size {
                    ModelSize::PotFraction(f) => format!("pot:{f}"),
                    ModelSize::Multiple(m) => format!("x:{m}"),
                    ModelSize::Absolute(chips) => format!("chips:{chips}"),
                    ModelSize::AllIn => "all_in".to_owned(),
                })
                .collect();
            sizes.sort();
            sizes.dedup();
            sizes
        })
        .collect();
    // The last level covers every deeper one, so repeating it says nothing.
    while levels.len() > 1 && levels[levels.len() - 1] == levels[levels.len() - 2] {
        levels.pop();
    }
    json!({
        "sizes": levels,
        "max_aggressions": config.max_aggressions,
        "always_all_in": config.always_all_in,
        "all_in_stack_fraction": config.all_in_stack_fraction,
    })
}

/// One form for every way of writing the same spot. Object keys are sorted by `serde_json`.
pub(crate) fn canonical(config: &PostflopConfig, ranges: &SpotRanges) -> Value {
    let mut flop: Vec<Card> = config.board.iter().copied().take(3).collect();
    flop.sort_unstable();
    let board: Vec<String> = flop
        .iter()
        .chain(config.board.iter().skip(3))
        .map(Card::to_string)
        .collect();
    let streets: Vec<Value> = config
        .streets
        .iter()
        .map(|s| {
            json!({
                "oop": canonical_betting(&s.oop),
                "ip": canonical_betting(&s.ip),
                "allow_donk": s.allow_donk,
                "merge_tolerance": s.merge_tolerance,
                "all_in_below_spr": s.all_in_below_spr,
            })
        })
        .collect();
    json!({
        "version": CANONICAL_VERSION,
        "board": board,
        "pot": config.pot,
        "stacks": [config.oop.stack, config.ip.stack],
        "positions": [config.oop.position.as_str(), config.ip.position.as_str()],
        "previous_aggressor": config.previous_aggressor.map(Side::index),
        "streets": streets,
        "ranges": [
            ranges.range(Side::Oop).to_text(),
            ranges.range(Side::Ip).to_text(),
        ],
        "rake": {"percent": config.rake.percent, "cap": config.rake.cap},
    })
}

/// Answer a postflop request.
pub(crate) fn handle(request: &Request, raw: &str) -> Result<Vec<Message>> {
    let (game, configuration) = parse_postflop(request)?;
    if configuration.dry_run {
        dry_run(&game, &configuration)
    } else if configuration.batch.is_some() {
        crate::postflop_solve::batch(&game, &configuration, raw)
    } else {
        crate::postflop_solve::single(&game, &configuration, raw)
    }
}

fn dry_run(game: &PostflopGame, configuration: &PostflopConfiguration) -> Result<Vec<Message>> {
    if configuration.batch.is_some() {
        return Err(unsupported(
            "a dry run sizes one spot; drop configuration.batch",
        ));
    }
    let (config, ranges) = spot(game, configuration)?;
    let tree = build_postflop_tree(&config)?;
    let sizing = crate::postflop_solve::sizing(configuration)?;
    let size = estimate::estimate_with(&tree, &ranges, &sizing)?;
    let compact = estimate::Sizing {
        compact: true,
        ..sizing
    };
    let compact = estimate::estimate_with(&tree, &ranges, &compact)?;
    size.check_budget(configuration.memory_budget_mb.saturating_mul(1 << 20))?;
    let form = canonical(&config, &ranges);
    let flop = texture(&config.board)?;
    let suits = match flop.suits {
        SuitTexture::Rainbow => "rainbow",
        SuitTexture::TwoTone => "two_tone",
        SuitTexture::Monotone => "monotone",
    };
    Ok(vec![Message::estimate(json!({
        "config_hash": fingerprint(&form.to_string()),
        "canonical": form,
        "effective_stack": chips_to_bb(config.oop.stack),
        "spr": config.oop.stack as f64 / config.pot as f64,
        "texture": {"suits": suits, "paired": flop.paired},
        "nodes": size.nodes,
        "decision_nodes": size.decision_nodes,
        "coverage": "full",
        "boards": size.boards,
        "boards_without_isomorphism": size.boards_without_isomorphism,
        "information_sets": size.information_sets,
        "memory_bytes": size.bytes,
        "memory_bytes_compact": compact.bytes,
        "memory_bytes_without_isomorphism": size.bytes_without_isomorphism,
    }))])
}

fn wire_size(size: &ModelSize) -> SizeSpec {
    match *size {
        ModelSize::PotFraction(f) => SizeSpec::PotFraction(f),
        ModelSize::Multiple(m) => SizeSpec::Multiple(m),
        ModelSize::Absolute(chips) => SizeSpec::Absolute(chips_to_bb(chips)),
        ModelSize::AllIn => SizeSpec::AllIn,
    }
}

fn wire_betting(config: &BettingConfig) -> PostflopBetting {
    PostflopBetting {
        sizes: config
            .sizes
            .iter()
            .map(|level| level.iter().map(wire_size).collect())
            .collect(),
        max_aggressions: config.max_aggressions,
        always_all_in: config.always_all_in,
        all_in_stack_fraction: config.all_in_stack_fraction,
    }
}

/// Expand `<sizing> <pot type> <depth in bb>` (for example `standard srp 100`) into the explicit
/// values of a flop spot, button against big blind. The caller adds variant, board and ranges.
pub fn preset(sizing: &str, pot_type: &str, depth_bb: &str) -> Result<Value> {
    let named = |full: &str, short: &str| full.split('/').any(|part| part == short);
    let profile = SizingProfile::ALL
        .into_iter()
        .find(|p| p.name() == sizing || named(p.name(), sizing))
        .ok_or_else(|| invalid("sizing is small, standard, large or geometric"))?;
    let pot_type = PotType::ALL
        .into_iter()
        .find(|p| p.name() == pot_type || named(p.name(), pot_type))
        .ok_or_else(|| invalid("pot type is srp, 3bet or 4bet"))?;
    let depth: u64 = depth_bb
        .parse()
        .map_err(|_| invalid("depth is a whole number of bb"))?;
    let (pot, stack) = pot_type.pot_and_stack(depth)?;
    let streets: Vec<PostflopStreet> = profile
        .streets(pot, stack, 3)?
        .iter()
        .map(|s| PostflopStreet {
            oop: wire_betting(&s.oop),
            ip: wire_betting(&s.ip),
            allow_donk: s.allow_donk,
            merge_tolerance: s.merge_tolerance,
            all_in_below_spr: s.all_in_below_spr,
        })
        .collect();
    // The button opens and 4-bets; the big blind 3-bets.
    let aggressor = if pot_type == PotType::ThreeBet {
        "oop"
    } else {
        "ip"
    };
    Ok(json!({
        "presets": [profile.name(), pot_type.name()],
        "game": {"pot": chips_to_bb(pot), "effective_stack": chips_to_bb(stack)},
        "configuration": {
            "street": "flop",
            "oop_position": "BB",
            "ip_position": "BTN",
            "previous_aggressor": aggressor,
            "streets": streets,
        },
    }))
}
