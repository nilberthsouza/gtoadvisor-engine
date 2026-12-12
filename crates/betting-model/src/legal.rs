use crate::{BettingConfig, SizeSpec};
use engine_core::{EngineError, Result};
use poker_core::{Action, BettingState, Phase, Street};
use std::collections::BTreeSet;

/// Round a non-negative chip amount computed in floating point.
fn to_chips(x: f64) -> u64 {
    if x.is_finite() && x > 0.0 {
        x.round() as u64
    } else {
        0
    }
}

/// The actions the configuration offers to the player to act, in a fixed order: fold, check,
/// call, then bets or raises by increasing size. Duplicates are merged (two specs that round to
/// the same amount, or sizes clamped to the minimum raise or to all-in, give one action).
///
/// Sizes below the minimum raise are raised to it; sizes above the player's chips become all-in.
/// A short all-in is offered when it is the only raise the player can make. A player whose
/// betting was not reopened by a short all-in (`BettingState::can_raise`) is offered no raise.
pub fn legal_actions(state: &BettingState, config: &BettingConfig) -> Result<Vec<Action>> {
    if state.phase() != Phase::Betting {
        return Err(EngineError::invalid_request("no decision is pending"));
    }
    let player = &state.players()[state.to_act()];
    let to_call = state.to_call();
    let commit = player.street_commit;
    let max_to = commit + player.stack;
    let current_bet = state.current_bet();
    let mut out = Vec::new();

    if to_call == 0 {
        out.push(Action::Check);
    } else {
        out.push(Action::Fold);
        let open_limp = state.street() == Street::Preflop && state.aggressions() == 0;
        if config.allow_open_limp || !open_limp {
            out.push(Action::Call);
        }
    }

    if max_to <= current_bet
        || state.aggressions() >= config.max_aggressions
        || !state.can_raise(state.to_act())
    {
        return Ok(out);
    }

    let min_to = if current_bet == 0 {
        state.big_blind().min(max_to)
    } else {
        (current_bet + state.last_raise()).min(max_to)
    };
    let pot_after_call = (state.pot() + to_call) as f64;
    let reference_bet = if current_bet == 0 {
        state.big_blind()
    } else {
        current_bet
    };

    let mut targets: BTreeSet<u64> = BTreeSet::new();
    for spec in config.specs_at(state.aggressions()) {
        let raw = match *spec {
            SizeSpec::PotFraction(f) => current_bet + to_chips(f * pot_after_call),
            SizeSpec::Multiple(m) => to_chips(m * reference_bet as f64),
            SizeSpec::Absolute(a) => a,
            SizeSpec::AllIn => max_to,
        };
        let mut to = raw.clamp(min_to, max_to);
        if let Some(fraction) = config.all_in_stack_fraction {
            if to as f64 >= fraction * max_to as f64 {
                to = max_to;
            }
        }
        targets.insert(to);
    }
    if config.always_all_in {
        targets.insert(max_to);
    }

    for to in targets {
        out.push(if current_bet == 0 {
            Action::Bet(to)
        } else {
            Action::Raise(to)
        });
    }
    Ok(out)
}
