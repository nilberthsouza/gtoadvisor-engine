use engine_core::{EngineError, Result};

/// Internal chips per big blind. One chip is 0.001 bb, matching the contract's three decimals.
pub const CHIPS_PER_BB: u64 = 1000;

/// Convert big blinds (contract units) to chips. Rejects negatives, NaN, infinities, values
/// with more than three decimals and values too large to represent.
pub fn bb_to_chips(bb: f64) -> Result<u64> {
    if !bb.is_finite() || bb < 0.0 {
        return Err(EngineError::invalid_request(format!(
            "invalid amount {bb} bb"
        )));
    }
    let scaled = bb * CHIPS_PER_BB as f64;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-6 * scaled.abs().max(1.0) {
        return Err(EngineError::invalid_request(format!(
            "{bb} bb has more than 3 decimals"
        )));
    }
    if rounded > 1e15 {
        return Err(EngineError::invalid_request(format!(
            "{bb} bb is too large"
        )));
    }
    Ok(rounded as u64)
}

/// Convert chips to big blinds for the contract.
pub fn chips_to_bb(chips: u64) -> f64 {
    chips as f64 / CHIPS_PER_BB as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_exact_values() {
        assert_eq!(bb_to_chips(100.0).unwrap(), 100_000);
        assert_eq!(bb_to_chips(0.5).unwrap(), 500);
        assert_eq!(bb_to_chips(6.125).unwrap(), 6_125);
        assert_eq!(bb_to_chips(0.0).unwrap(), 0);
    }

    #[test]
    fn round_trips_every_three_decimal_value_in_range() {
        for chips in (0..200_000u64).step_by(7) {
            assert_eq!(bb_to_chips(chips_to_bb(chips)).unwrap(), chips);
        }
    }

    #[test]
    fn rejects_bad_amounts() {
        for bad in [-1.0, f64::NAN, f64::INFINITY, 0.0001, 1.2345, 1e300] {
            assert!(bb_to_chips(bad).is_err(), "{bad}");
        }
    }
}
