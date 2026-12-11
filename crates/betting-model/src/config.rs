use engine_core::{EngineError, Result};

/// How one bet or raise size is specified. All of them produce a "raise to" total for the street.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeSpec {
    /// A fraction of the pot after the acting player calls: `current_bet + f * (pot + to_call)`.
    /// With no bet yet this is `f * pot`. `1.0` is a pot-sized bet or raise.
    PotFraction(f64),
    /// A multiple of the current bet (of the big blind when nothing has been bet yet), so
    /// `Multiple(2.5)` preflop opens to 2.5 bb and `Multiple(3.0)` facing an open is a 3x 3-bet.
    Multiple(f64),
    /// A fixed total in chips for the street.
    Absolute(u64),
    /// All the player's chips.
    AllIn,
}

/// Betting structure offered to the solver.
#[derive(Debug, Clone, PartialEq)]
pub struct BettingConfig {
    /// Size options by aggression depth: entry 0 is used when no bet or raise has been made on
    /// the street (an open or a bet), entry 1 when facing one (a 3-bet or a raise), and so on.
    /// The last entry applies to every deeper level.
    pub sizes: Vec<Vec<SizeSpec>>,
    /// No bets or raises once this many have been made on the street (at least 1).
    pub max_aggressions: u32,
    /// Always offer all-in as an extra option whenever raising is possible.
    pub always_all_in: bool,
    /// A bet or raise using at least this fraction of the player's chips on the street becomes
    /// all-in, so the tree has no tiny leftover stacks. `None` disables the rule.
    pub all_in_stack_fraction: Option<f64>,
    /// Preflop only: may players call the big blind without raising ("open limp")? When false,
    /// a player facing only the blinds must fold or raise.
    pub allow_open_limp: bool,
}

impl BettingConfig {
    /// Check the configuration is usable.
    pub fn validate(&self) -> Result<()> {
        let bad = |m: &str| Err(EngineError::invalid_request(format!("betting config: {m}")));
        if self.sizes.is_empty() {
            return bad("sizes needs at least one level");
        }
        if self.max_aggressions == 0 {
            return bad("max_aggressions must be at least 1");
        }
        if let Some(f) = self.all_in_stack_fraction {
            if !(f.is_finite() && f > 0.0 && f <= 1.0) {
                return bad("all_in_stack_fraction must be in (0, 1]");
            }
        }
        for (level, specs) in self.sizes.iter().enumerate() {
            if specs.is_empty() && !self.always_all_in {
                return bad(&format!("level {level} offers no size and all-in is off"));
            }
            for spec in specs {
                match *spec {
                    SizeSpec::PotFraction(f) | SizeSpec::Multiple(f) => {
                        if !(f.is_finite() && f > 0.0) {
                            return bad(&format!("level {level}: size {f} must be positive"));
                        }
                    }
                    SizeSpec::Absolute(0) => {
                        return bad(&format!("level {level}: absolute size 0"))
                    }
                    SizeSpec::Absolute(_) | SizeSpec::AllIn => {}
                }
            }
        }
        Ok(())
    }

    /// Size options that apply at the given aggression depth.
    pub fn specs_at(&self, depth: u32) -> &[SizeSpec] {
        let last = self.sizes.len() - 1;
        &self.sizes[(depth as usize).min(last)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> BettingConfig {
        BettingConfig {
            sizes: vec![vec![SizeSpec::Multiple(2.5)], vec![SizeSpec::Multiple(3.0)]],
            max_aggressions: 4,
            always_all_in: false,
            all_in_stack_fraction: Some(0.67),
            allow_open_limp: false,
        }
    }

    #[test]
    fn valid_config_passes_and_levels_saturate() {
        let c = ok();
        c.validate().unwrap();
        assert_eq!(c.specs_at(0), &[SizeSpec::Multiple(2.5)]);
        assert_eq!(c.specs_at(1), &[SizeSpec::Multiple(3.0)]);
        assert_eq!(c.specs_at(9), &[SizeSpec::Multiple(3.0)]);
    }

    #[test]
    fn rejects_unusable_configs() {
        let mut c = ok();
        c.sizes.clear();
        assert!(c.validate().is_err());
        let mut c = ok();
        c.max_aggressions = 0;
        assert!(c.validate().is_err());
        let mut c = ok();
        c.all_in_stack_fraction = Some(0.0);
        assert!(c.validate().is_err());
        c.all_in_stack_fraction = Some(1.5);
        assert!(c.validate().is_err());
        c.all_in_stack_fraction = Some(f64::NAN);
        assert!(c.validate().is_err());
        let mut c = ok();
        c.sizes = vec![vec![SizeSpec::PotFraction(-0.5)]];
        assert!(c.validate().is_err());
        c.sizes = vec![vec![SizeSpec::Multiple(f64::INFINITY)]];
        assert!(c.validate().is_err());
        c.sizes = vec![vec![SizeSpec::Absolute(0)]];
        assert!(c.validate().is_err());
        c.sizes = vec![vec![]];
        assert!(c.validate().is_err());
        c.always_all_in = true;
        assert!(
            c.validate().is_ok(),
            "an empty level is fine when all-in is always offered"
        );
    }
}
