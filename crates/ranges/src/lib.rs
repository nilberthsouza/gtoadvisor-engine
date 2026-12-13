//! A range is a weight in `[0, 1]` for each of the 1326 starting combos.
//!
//! # Text syntax
//! Comma-separated tokens, each `spec` or `spec:weight` (weight defaults to 1):
//!
//! | spec | meaning |
//! |---|---|
//! | `AsKd` | one combo |
//! | `QQ` | a pair (6 combos) |
//! | `AKs` / `AKo` / `AK` | suited, offsuit, or both (higher rank first) |
//! | `QQ+` | pairs from QQ up to AA |
//! | `ATs+` | `ATs`, `AJs`, `AQs`, `AKs` (the lower rank rises to just below the higher) |
//! | `22-77` | pair range |
//! | `A2s-A5s` | same higher rank, lower rank range |
//! | `T9s-54s` | same gap, both ranks shift (suited or offsuit connectors and the like) |
//!
//! A later token overwrites the weights an earlier one set for the same combos ("last wins"):
//! `AA,AA:0.5` is AA at 0.5. An empty string is the empty range.

use cards::{Card, CardSet, Combo, HandClass, Rank, NUM_CLASSES, NUM_COMBOS};
use engine_core::{EngineError, Result};
use std::fmt;
use std::str::FromStr;

/// Weights over all combos.
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    weights: Vec<f64>,
}

impl Default for Range {
    fn default() -> Range {
        Range::empty()
    }
}

fn check_weight(w: f64) -> Result<f64> {
    if w.is_finite() && (0.0..=1.0).contains(&w) {
        Ok(w)
    } else {
        Err(EngineError::invalid_request(format!(
            "weight {w} must be between 0 and 1"
        )))
    }
}

impl Range {
    /// No combos.
    pub fn empty() -> Range {
        Range {
            weights: vec![0.0; NUM_COMBOS],
        }
    }

    /// Every combo at weight 1.
    pub fn full() -> Range {
        Range {
            weights: vec![1.0; NUM_COMBOS],
        }
    }

    /// One combo at weight 1.
    pub fn single(combo: Combo) -> Range {
        let mut r = Range::empty();
        r.weights[combo.index()] = 1.0;
        r
    }

    /// Weight of a combo.
    pub fn weight(&self, combo: Combo) -> f64 {
        self.weights[combo.index()]
    }

    /// Set the weight of a combo (must be in `[0, 1]`).
    pub fn set(&mut self, combo: Combo, weight: f64) -> Result<()> {
        self.weights[combo.index()] = check_weight(weight)?;
        Ok(())
    }

    /// Sum of all weights (expected number of combos).
    pub fn total_weight(&self) -> f64 {
        self.weights.iter().sum()
    }

    /// Number of combos with positive weight.
    pub fn combo_count(&self) -> usize {
        self.weights.iter().filter(|&&w| w > 0.0).count()
    }

    /// True when no combo has positive weight.
    pub fn is_empty(&self) -> bool {
        self.combo_count() == 0
    }

    /// Combos with positive weight, in index order.
    pub fn combos(&self) -> impl Iterator<Item = (Combo, f64)> + '_ {
        self.weights
            .iter()
            .enumerate()
            .filter(|(_, w)| **w > 0.0)
            .filter_map(|(i, &w)| Combo::from_index(i).map(|c| (c, w)))
    }

    /// Every combo of a hand class at that class's weight; `weights` is indexed by class (169
    /// entries). This is the shape of a preflop solver's strategy.
    pub fn from_class_weights(weights: &[f64]) -> Result<Range> {
        if weights.len() != NUM_CLASSES {
            return Err(EngineError::invalid_request(format!(
                "expected {NUM_CLASSES} class weights, got {}",
                weights.len()
            )));
        }
        let mut range = Range::empty();
        for (index, &weight) in weights.iter().enumerate() {
            if let Some(class) = HandClass::from_index(index) {
                for combo in class.combos() {
                    range.set(combo, weight)?;
                }
            }
        }
        Ok(range)
    }

    /// A copy without the combos that use any dead card (board, other players' cards).
    pub fn without(&self, dead: CardSet) -> Range {
        let mut out = self.clone();
        for (i, w) in out.weights.iter_mut().enumerate() {
            if *w > 0.0 && Combo::from_index(i).is_some_and(|c| c.conflicts_with(dead)) {
                *w = 0.0;
            }
        }
        out
    }

    /// Parse the text syntax described in the module documentation.
    pub fn parse(text: &str) -> Result<Range> {
        let mut range = Range::empty();
        if text.trim().is_empty() {
            return Ok(range);
        }
        for token in text.split(',') {
            let token = token.trim();
            if token.is_empty() {
                return Err(EngineError::invalid_request("empty token in range"));
            }
            let (spec, weight) = match token.split_once(':') {
                Some((spec, w)) => {
                    let w: f64 = w.trim().parse().map_err(|_| {
                        EngineError::invalid_request(format!("invalid weight in {token:?}"))
                    })?;
                    (spec.trim(), check_weight(w)?)
                }
                None => (token, 1.0),
            };
            range.apply(spec, weight)?;
        }
        Ok(range)
    }

    /// Build from `(spec, weight)` pairs, as the contract's `ranges` objects provide
    /// (`{"AKs": 1, "QQ": 0.5}`). Specs use the same syntax, including `+` and `-`. Pairs are
    /// applied in the given order.
    pub fn from_weights<'a, I>(items: I) -> Result<Range>
    where
        I: IntoIterator<Item = (&'a str, f64)>,
    {
        let mut range = Range::empty();
        for (spec, weight) in items {
            range.apply(spec.trim(), check_weight(weight)?)?;
        }
        Ok(range)
    }

    fn apply(&mut self, spec: &str, weight: f64) -> Result<()> {
        for combo in parse_spec(spec)? {
            self.weights[combo.index()] = weight;
        }
        Ok(())
    }

    /// Canonical text: a class token when all its combos share a weight, single combos
    /// otherwise. `Range::parse(&r.to_text())` gives back `r`.
    pub fn to_text(&self) -> String {
        let mut tokens: Vec<String> = Vec::new();
        for index in 0..NUM_CLASSES {
            let Some(class) = HandClass::from_index(index) else {
                continue;
            };
            let combos = class.combos();
            let first = self.weight(combos[0]);
            let uniform = combos.iter().all(|&c| self.weight(c) == first);
            if uniform {
                if first > 0.0 {
                    tokens.push(with_weight(&class.to_string(), first));
                }
            } else {
                for c in combos {
                    let w = self.weight(c);
                    if w > 0.0 {
                        tokens.push(with_weight(&c.to_string(), w));
                    }
                }
            }
        }
        tokens.join(",")
    }
}

fn with_weight(spec: &str, w: f64) -> String {
    if w == 1.0 {
        spec.to_owned()
    } else {
        format!("{spec}:{w}")
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}

impl FromStr for Range {
    type Err = EngineError;
    fn from_str(s: &str) -> Result<Range> {
        Range::parse(s)
    }
}

// ---- spec parsing ------------------------------------------------------------------------------

/// `hi`/`lo` ranks and, for non-pairs, `Some(true)` suited, `Some(false)` offsuit, `None` both.
#[derive(Debug, Clone, Copy)]
struct Shape {
    hi: Rank,
    lo: Rank,
    suited: Option<bool>,
}

impl Shape {
    fn is_pair(self) -> bool {
        self.hi == self.lo
    }
}

fn bad(spec: &str) -> EngineError {
    EngineError::invalid_request(format!("invalid range spec {spec:?}"))
}

fn parse_shape(spec: &str) -> Result<Shape> {
    let chars: Vec<char> = spec.chars().collect();
    let (a, b, kind) = match chars.as_slice() {
        [a, b] => (*a, *b, None),
        [a, b, k] => (*a, *b, Some(*k)),
        _ => return Err(bad(spec)),
    };
    let hi = Rank::from_char(a).ok_or_else(|| bad(spec))?;
    let lo = Rank::from_char(b).ok_or_else(|| bad(spec))?;
    if hi == lo {
        return if kind.is_none() {
            Ok(Shape {
                hi,
                lo,
                suited: None,
            })
        } else {
            Err(bad(spec))
        };
    }
    if hi < lo {
        return Err(EngineError::invalid_request(format!(
            "{spec:?}: write the higher rank first"
        )));
    }
    let suited = match kind {
        None => None,
        Some('s') => Some(true),
        Some('o') => Some(false),
        Some(_) => return Err(bad(spec)),
    };
    Ok(Shape { hi, lo, suited })
}

fn classes_of(shape: Shape) -> Vec<HandClass> {
    if shape.is_pair() {
        return vec![HandClass::pair(shape.hi)];
    }
    let mut out = Vec::new();
    for suited in [true, false] {
        if shape.suited.is_none() || shape.suited == Some(suited) {
            if let Ok(class) = HandClass::new(shape.hi, shape.lo, suited) {
                out.push(class);
            }
        }
    }
    out
}

fn shapes_to_combos(shapes: &[Shape]) -> Vec<Combo> {
    shapes
        .iter()
        .flat_map(|&s| classes_of(s))
        .flat_map(HandClass::combos)
        .collect()
}

fn rank_at(v: u8) -> Result<Rank> {
    Rank::from_value(v).ok_or_else(|| EngineError::internal("rank out of range"))
}

fn parse_spec(spec: &str) -> Result<Vec<Combo>> {
    if spec.len() == 4 && spec.is_ascii() {
        if let Ok(combo) = spec.parse::<Combo>() {
            return Ok(vec![combo]);
        }
    }
    if let Some((a, b)) = spec.split_once('-') {
        return parse_dash(spec, parse_shape(a.trim())?, parse_shape(b.trim())?);
    }
    if let Some(base) = spec.strip_suffix('+') {
        let shape = parse_shape(base.trim())?;
        let mut shapes = Vec::new();
        if shape.is_pair() {
            for v in shape.hi.value()..=12 {
                let r = rank_at(v)?;
                shapes.push(Shape {
                    hi: r,
                    lo: r,
                    suited: None,
                });
            }
        } else {
            for v in shape.lo.value()..shape.hi.value() {
                shapes.push(Shape {
                    hi: shape.hi,
                    lo: rank_at(v)?,
                    suited: shape.suited,
                });
            }
        }
        return Ok(shapes_to_combos(&shapes));
    }
    Ok(shapes_to_combos(&[parse_shape(spec)?]))
}

fn parse_dash(spec: &str, a: Shape, b: Shape) -> Result<Vec<Combo>> {
    if a.is_pair() != b.is_pair() || a.suited != b.suited {
        return Err(EngineError::invalid_request(format!(
            "{spec:?}: both ends of a range must be the same kind of hand"
        )));
    }
    let mut shapes = Vec::new();
    if a.is_pair() {
        let (lo, hi) = (
            a.hi.value().min(b.hi.value()),
            a.hi.value().max(b.hi.value()),
        );
        for v in lo..=hi {
            let r = rank_at(v)?;
            shapes.push(Shape {
                hi: r,
                lo: r,
                suited: None,
            });
        }
    } else if a.hi == b.hi {
        let (lo, hi) = (
            a.lo.value().min(b.lo.value()),
            a.lo.value().max(b.lo.value()),
        );
        for v in lo..=hi {
            shapes.push(Shape {
                hi: a.hi,
                lo: rank_at(v)?,
                suited: a.suited,
            });
        }
    } else if a.hi.value() - a.lo.value() == b.hi.value() - b.lo.value() {
        let gap = a.hi.value() - a.lo.value();
        let (lo, hi) = (
            a.hi.value().min(b.hi.value()),
            a.hi.value().max(b.hi.value()),
        );
        for v in lo..=hi {
            shapes.push(Shape {
                hi: rank_at(v)?,
                lo: rank_at(v - gap)?,
                suited: a.suited,
            });
        }
    } else {
        return Err(EngineError::invalid_request(format!(
            "{spec:?}: ends must share the higher rank or the gap between ranks"
        )));
    }
    Ok(shapes_to_combos(&shapes))
}

/// Every card, for callers that need a dead-card set from a board.
pub fn dead_cards(cards: &[Card]) -> Result<CardSet> {
    CardSet::from_cards(cards)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Range {
        Range::parse(s).unwrap()
    }

    #[test]
    fn combo_counts_of_basic_specs() {
        assert_eq!(r("AA").combo_count(), 6);
        assert_eq!(r("AKs").combo_count(), 4);
        assert_eq!(r("AKo").combo_count(), 12);
        assert_eq!(r("AK").combo_count(), 16);
        assert_eq!(r("AsKd").combo_count(), 1);
        assert_eq!(r("").combo_count(), 0);
        assert!(r("  ").is_empty());
    }

    #[test]
    fn plus_ranges() {
        assert_eq!(r("QQ+").combo_count(), 18);
        assert_eq!(r("22+").combo_count(), 13 * 6);
        assert_eq!(r("ATs+").combo_count(), 16);
        assert_eq!(r("A5s+").combo_count(), 9 * 4);
        assert_eq!(r("KQs+").combo_count(), 4);
        assert_eq!(r("AKs+").combo_count(), 4);
        assert_eq!(r("AT+").combo_count(), 4 * 16);
        assert_eq!(r("T9o+").combo_count(), 12);
    }

    #[test]
    fn dash_ranges() {
        assert_eq!(r("22-55").combo_count(), 24);
        assert_eq!(r("55-22").combo_count(), 24);
        assert_eq!(r("A2s-A5s").combo_count(), 16);
        assert_eq!(r("T9s-54s").combo_count(), 24);
        assert_eq!(r("JTs-76s").combo_count(), 5 * 4);
        assert_eq!(r("A2s-A5s"), r("A2s,A3s,A4s,A5s"));
    }

    #[test]
    fn weights_and_last_wins() {
        assert_eq!(r("AA:0.5").total_weight(), 3.0);
        assert_eq!(r("AA,AA:0.5").total_weight(), 3.0);
        assert_eq!(r("AA:0.5,AA").total_weight(), 6.0);
        assert_eq!(r("AA,AsAh:0").combo_count(), 5);
        let c: Combo = "AsAh".parse().unwrap();
        assert_eq!(r("AA:0.25").weight(c), 0.25);
    }

    #[test]
    fn rejects_bad_text() {
        for bad in [
            "AA,,KK", "AA,", ",AA", "A", "AKx", "AAs", "KA", "KAs", "AsAs", "AA:abc", "AA:1.5",
            "AA:-0.1", "AA:nan", "22-AKs", "AKs-QJo", "A2s-K5s", "AA-KKs", "XX", "AKs+:2", "AsKd+",
        ] {
            assert!(Range::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn set_validates_weights() {
        let mut range = Range::empty();
        let c: Combo = "AsKd".parse().unwrap();
        assert!(range.set(c, 1.2).is_err());
        assert!(range.set(c, f64::NAN).is_err());
        range.set(c, 0.3).unwrap();
        assert_eq!(range.weight(c), 0.3);
    }

    #[test]
    fn full_and_single() {
        assert_eq!(Range::full().combo_count(), 1326);
        assert_eq!(Range::full().total_weight(), 1326.0);
        let c: Combo = "7h2c".parse().unwrap();
        assert_eq!(Range::single(c).combo_count(), 1);
    }

    #[test]
    fn dead_cards_remove_combos() {
        let board = ["As", "Kd", "7h"].map(|s| s.parse::<Card>().unwrap());
        let dead = dead_cards(&board).unwrap();
        // AA loses the combos that contain the ace of spades: 3 of 6 remain.
        assert_eq!(r("AA").without(dead).combo_count(), 3);
        // AKs loses AsKs (ace of spades) and AdKd (king of diamonds): 2 of 4 remain.
        assert_eq!(r("AKs").without(dead).combo_count(), 2);
    }

    #[test]
    fn text_round_trip() {
        for text in [
            "",
            "AA",
            "AA:0.5",
            "AKs,QQ:0.25,T9o:0.3",
            "22+,A2s+,KTs+",
            "AsKd,AhKc:0.5",
            "AsAh,AA:0.5,KK",
            "AA,AsAh:0.2",
        ] {
            let range = r(text);
            let again = r(&range.to_text());
            assert_eq!(again, range, "{text:?} -> {:?}", range.to_text());
        }
        assert_eq!(r("AKs,AKo").to_text(), "AKs,AKo");
        assert_eq!(r("AA:0.5").to_text(), "AA:0.5");
    }

    #[test]
    fn contract_style_weights() {
        let range = Range::from_weights([("AKs", 1.0), ("QQ", 0.5), ("22-44", 1.0)]).unwrap();
        assert_eq!(range.combo_count(), 4 + 6 + 18);
        assert!(Range::from_weights([("AKs", 2.0)]).is_err());
        assert!(Range::from_weights([("Zz", 1.0)]).is_err());
    }
}
