use engine_core::{EngineError, Result};

/// Rake taken from the pot at the end of a hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RakeConfig {
    /// Percent of the pot (0 to 100).
    pub percent: f64,
    /// Largest rake in chips; `None` means uncapped. A cap of `Some(0)` means no rake.
    pub cap: Option<u64>,
    /// Take no rake from hands that end before the flop. The contract does not carry this flag
    /// yet, so a caller must state it explicitly rather than rely on a default.
    pub no_flop_no_drop: bool,
}

impl RakeConfig {
    /// No rake.
    pub const fn none() -> RakeConfig {
        RakeConfig {
            percent: 0.0,
            cap: None,
            no_flop_no_drop: false,
        }
    }

    /// Check the configuration is usable.
    pub fn validate(&self) -> Result<()> {
        if !(self.percent.is_finite() && (0.0..=100.0).contains(&self.percent)) {
            return Err(EngineError::invalid_request(format!(
                "rake percent {} must be between 0 and 100",
                self.percent
            )));
        }
        Ok(())
    }

    /// Rake in chips (rounded down) for a final `pot`. `saw_flop` is whether the hand reached
    /// the flop (an all-in preflop counts: the board is still dealt).
    pub fn rake(&self, pot: u64, saw_flop: bool) -> u64 {
        if self.percent <= 0.0 || (self.no_flop_no_drop && !saw_flop) {
            return 0;
        }
        let raw = (pot as f64 * self.percent / 100.0).floor() as u64;
        match self.cap {
            Some(cap) => raw.min(cap),
            None => raw,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(percent: f64, cap: Option<u64>, nfnd: bool) -> RakeConfig {
        RakeConfig {
            percent,
            cap,
            no_flop_no_drop: nfnd,
        }
    }

    #[test]
    fn percent_of_pot_rounded_down() {
        assert_eq!(cfg(5.0, None, false).rake(10_000, true), 500);
        assert_eq!(cfg(5.0, None, false).rake(10_019, true), 500);
        assert_eq!(cfg(2.5, None, false).rake(1_000, true), 25);
    }

    #[test]
    fn cap_limits_the_rake() {
        assert_eq!(cfg(5.0, Some(300), false).rake(10_000, true), 300);
        assert_eq!(cfg(5.0, Some(0), false).rake(10_000, true), 0);
        assert_eq!(cfg(5.0, Some(900), false).rake(10_000, true), 500);
    }

    #[test]
    fn no_flop_no_drop() {
        assert_eq!(cfg(5.0, None, true).rake(10_000, false), 0);
        assert_eq!(cfg(5.0, None, true).rake(10_000, true), 500);
        assert_eq!(cfg(5.0, None, false).rake(10_000, false), 500);
    }

    #[test]
    fn zero_rake_and_validation() {
        assert_eq!(RakeConfig::none().rake(1_000_000, true), 0);
        assert!(cfg(-1.0, None, false).validate().is_err());
        assert!(cfg(100.5, None, false).validate().is_err());
        assert!(cfg(f64::NAN, None, false).validate().is_err());
        assert!(cfg(100.0, None, false).validate().is_ok());
    }

    #[test]
    fn rake_never_exceeds_the_pot() {
        for pot in [0u64, 1, 7, 999, 123_456] {
            assert!(cfg(100.0, None, false).rake(pot, true) <= pot);
        }
    }
}
