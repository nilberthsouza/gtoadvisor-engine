//! Named, versioned spots and sizing profiles. They are a convenience: a preset expands into the
//! explicit values of a configuration and is never applied behind the caller's back.

use betting_model::{BettingConfig, SizeSpec};
use engine_core::{EngineError, Result};
use poker_core::CHIPS_PER_BB;

use crate::StreetBetting;

/// Effective stacks offered as presets, in bb, counted before the preflop betting.
pub const STACK_DEPTHS_BB: [u64; 3] = [40, 100, 200];

/// How the pot was built preflop: button against big blind, small blind folded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PotType {
    /// Single raised pot: a 2.5 bb open, called.
    SingleRaised,
    /// 3-bet to 8 bb, called.
    ThreeBet,
    /// 4-bet to 22 bb, called.
    FourBet,
}

impl PotType {
    /// Every preset pot.
    pub const ALL: [PotType; 3] = [PotType::SingleRaised, PotType::ThreeBet, PotType::FourBet];

    /// Preset name.
    pub const fn name(self) -> &'static str {
        match self {
            PotType::SingleRaised => "srp/v1",
            PotType::ThreeBet => "3bet/v1",
            PotType::FourBet => "4bet/v1",
        }
    }

    /// Pot and stack behind, in chips, for a starting stack of `depth_bb`.
    pub fn pot_and_stack(self, depth_bb: u64) -> Result<(u64, u64)> {
        let raise_to = match self {
            PotType::SingleRaised => 2500,
            PotType::ThreeBet => 8000,
            PotType::FourBet => 22_000,
        };
        let depth = depth_bb.saturating_mul(CHIPS_PER_BB);
        if depth <= raise_to {
            return Err(EngineError::invalid_request(format!(
                "{} needs more than {} bb",
                self.name(),
                raise_to / CHIPS_PER_BB
            )));
        }
        // Both players put in the last raise; the small blind's half blind is dead money.
        Ok((2 * raise_to + CHIPS_PER_BB / 2, depth - raise_to))
    }
}

/// Effective stack for a stack-to-pot ratio, rounded to the nearest chip.
pub fn stack_for_spr(pot: u64, spr: f64) -> Result<u64> {
    let stack = (pot as f64 * spr).round();
    if !(spr.is_finite() && spr > 0.0 && (1.0..=1e15).contains(&stack)) {
        return Err(EngineError::invalid_request(format!(
            "spr {spr} gives no usable stack for a pot of {pot} chips"
        )));
    }
    Ok(stack as u64)
}

/// The pot fraction that, bet and called on each of `streets` streets, puts the stack all-in on
/// the last one.
pub fn geometric_fraction(pot: u64, stack: u64, streets: u32) -> Result<f64> {
    if pot == 0 || stack == 0 || !(1..=3).contains(&streets) {
        return Err(EngineError::invalid_request(
            "geometric sizing needs a pot, a stack and 1 to 3 streets",
        ));
    }
    let growth = (2.0 * stack as f64 + pot as f64) / pot as f64;
    Ok((growth.powf(1.0 / f64::from(streets)) - 1.0) / 2.0)
}

/// A set of bet and raise sizes used on every street by both players.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizingProfile {
    /// Bet a third of the pot; raise 2.5x.
    Small,
    /// Bet a third or three quarters; raise 3x.
    Standard,
    /// Bet three quarters or 1.25 pot; raise 3.5x.
    Large,
    /// One size per street that reaches all-in on the river.
    Geometric,
}

impl SizingProfile {
    /// Every profile.
    pub const ALL: [SizingProfile; 4] = [
        SizingProfile::Small,
        SizingProfile::Standard,
        SizingProfile::Large,
        SizingProfile::Geometric,
    ];

    /// Preset name.
    pub const fn name(self) -> &'static str {
        match self {
            SizingProfile::Small => "sizing/small/v1",
            SizingProfile::Standard => "sizing/standard/v1",
            SizingProfile::Large => "sizing/large/v1",
            SizingProfile::Geometric => "sizing/geometric/v1",
        }
    }

    /// Explicit betting for `streets` streets (those still to be played) of a spot with this pot
    /// and stack.
    pub fn streets(self, pot: u64, stack: u64, streets: u32) -> Result<Vec<StreetBetting>> {
        use SizeSpec::{Multiple, PotFraction};
        let (bets, raises) = match self {
            SizingProfile::Small => (vec![PotFraction(0.33)], vec![Multiple(2.5)]),
            SizingProfile::Standard => (
                vec![PotFraction(0.33), PotFraction(0.75)],
                vec![Multiple(3.0)],
            ),
            SizingProfile::Large => (
                vec![PotFraction(0.75), PotFraction(1.25)],
                vec![Multiple(3.5)],
            ),
            SizingProfile::Geometric => {
                let f = PotFraction(geometric_fraction(pot, stack, streets)?);
                (vec![f], vec![f])
            }
        };
        let betting = BettingConfig {
            sizes: vec![bets, raises],
            max_aggressions: 3,
            always_all_in: false,
            all_in_stack_fraction: Some(0.67),
            allow_open_limp: false,
        };
        let street = StreetBetting {
            oop: betting.clone(),
            ip: betting,
            allow_donk: true,
            merge_tolerance: Some(0.1),
            all_in_below_spr: None,
        };
        Ok(vec![street; streets as usize])
    }
}
