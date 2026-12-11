use crate::{Combo, Rank, Suit, NUM_CLASSES};
use engine_core::EngineError;
use std::fmt;
use std::str::FromStr;

/// Shape of a starting-hand class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClassKind {
    /// Pocket pair (`QQ`).
    Pair,
    /// Same suit (`AKs`).
    Suited,
    /// Different suits (`AKo`).
    Offsuit,
}

/// One of the 169 starting-hand classes. For non-pairs `high > low`; pairs have equal ranks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HandClass {
    kind: ClassKind,
    high: Rank,
    low: Rank,
}

fn tri(hi: usize, lo: usize) -> usize {
    hi * (hi - 1) / 2 + lo
}

impl HandClass {
    /// Pocket pair of `rank`.
    pub const fn pair(rank: Rank) -> HandClass {
        HandClass {
            kind: ClassKind::Pair,
            high: rank,
            low: rank,
        }
    }

    /// Non-pair class. The ranks may come in any order but must differ.
    pub fn new(a: Rank, b: Rank, suited: bool) -> Result<HandClass, EngineError> {
        if a == b {
            return Err(EngineError::invalid_request(
                "a pair is neither suited nor offsuit",
            ));
        }
        let (high, low) = if a > b { (a, b) } else { (b, a) };
        let kind = if suited {
            ClassKind::Suited
        } else {
            ClassKind::Offsuit
        };
        Ok(HandClass { kind, high, low })
    }

    /// Class of a combo.
    pub fn of(combo: Combo) -> HandClass {
        let (a, b) = (combo.high(), combo.low());
        if a.rank() == b.rank() {
            HandClass::pair(a.rank())
        } else {
            let (hi, lo) = if a.rank() > b.rank() {
                (a.rank(), b.rank())
            } else {
                (b.rank(), a.rank())
            };
            let kind = if a.suit() == b.suit() {
                ClassKind::Suited
            } else {
                ClassKind::Offsuit
            };
            HandClass {
                kind,
                high: hi,
                low: lo,
            }
        }
    }

    /// Kind.
    pub const fn kind(self) -> ClassKind {
        self.kind
    }

    /// Higher rank.
    pub const fn high(self) -> Rank {
        self.high
    }

    /// Lower rank (equal to `high` for pairs).
    pub const fn low(self) -> Rank {
        self.low
    }

    /// Index `0..169`: pairs `0..13`, suited `13..91`, offsuit `91..169`.
    pub fn index(self) -> usize {
        let (hi, lo) = (self.high.value() as usize, self.low.value() as usize);
        match self.kind {
            ClassKind::Pair => hi,
            ClassKind::Suited => 13 + tri(hi, lo),
            ClassKind::Offsuit => 91 + tri(hi, lo),
        }
    }

    /// Class for an index, or `None` when `index >= 169`.
    pub fn from_index(index: usize) -> Option<HandClass> {
        if index >= NUM_CLASSES {
            return None;
        }
        if index < 13 {
            return Some(HandClass::pair(Rank::from_value(index as u8)?));
        }
        let (kind, t) = if index < 91 {
            (ClassKind::Suited, index - 13)
        } else {
            (ClassKind::Offsuit, index - 91)
        };
        let mut hi = 1usize;
        while tri(hi + 1, 0) <= t {
            hi += 1;
        }
        let lo = t - tri(hi, 0);
        Some(HandClass {
            kind,
            high: Rank::from_value(hi as u8)?,
            low: Rank::from_value(lo as u8)?,
        })
    }

    /// All 169 classes in index order.
    pub fn all() -> impl Iterator<Item = HandClass> {
        (0..NUM_CLASSES).filter_map(HandClass::from_index)
    }

    /// Number of combos: 6, 4 or 12.
    pub const fn combo_count(self) -> usize {
        match self.kind {
            ClassKind::Pair => 6,
            ClassKind::Suited => 4,
            ClassKind::Offsuit => 12,
        }
    }

    /// Every combo of the class, in index order.
    pub fn combos(self) -> Vec<Combo> {
        let mut out = Vec::with_capacity(self.combo_count());
        for s1 in Suit::ALL {
            for s2 in Suit::ALL {
                let ok = match self.kind {
                    ClassKind::Pair => s1 < s2,
                    ClassKind::Suited => s1 == s2,
                    ClassKind::Offsuit => s1 != s2,
                };
                if ok {
                    let a = crate::Card::new(self.high, s1);
                    let b = crate::Card::new(self.low, s2);
                    if let Ok(c) = Combo::new(a, b) {
                        out.push(c);
                    }
                }
            }
        }
        out.sort();
        out
    }
}

impl fmt::Display for HandClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = match self.kind {
            ClassKind::Pair => "",
            ClassKind::Suited => "s",
            ClassKind::Offsuit => "o",
        };
        write!(f, "{}{}{}", self.high, self.low, suffix)
    }
}

impl FromStr for HandClass {
    type Err = EngineError;

    /// `QQ`, `AKs`, `T9o`. A non-pair without `s` or `o` is ambiguous and rejected.
    fn from_str(s: &str) -> Result<HandClass, EngineError> {
        let bad = || EngineError::invalid_request(format!("invalid hand class {s:?}"));
        let chars: Vec<char> = s.chars().collect();
        match chars.as_slice() {
            [a, b] => {
                let (a, b) = (
                    Rank::from_char(*a).ok_or_else(bad)?,
                    Rank::from_char(*b).ok_or_else(bad)?,
                );
                if a == b {
                    Ok(HandClass::pair(a))
                } else {
                    Err(bad())
                }
            }
            [a, b, t] => {
                let (a, b) = (
                    Rank::from_char(*a).ok_or_else(bad)?,
                    Rank::from_char(*b).ok_or_else(bad)?,
                );
                let suited = match *t {
                    's' => true,
                    'o' => false,
                    _ => return Err(bad()),
                };
                if a <= b {
                    Err(bad())
                } else {
                    HandClass::new(a, b, suited)
                }
            }
            _ => Err(bad()),
        }
    }
}

crate::serde_as_str!(HandClass);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_are_169_classes_with_matching_indices() {
        let all: Vec<HandClass> = HandClass::all().collect();
        assert_eq!(all.len(), 169);
        for (i, c) in all.iter().enumerate() {
            assert_eq!(c.index(), i);
        }
        assert_eq!(
            all.iter().filter(|c| c.kind() == ClassKind::Pair).count(),
            13
        );
        assert_eq!(
            all.iter().filter(|c| c.kind() == ClassKind::Suited).count(),
            78
        );
        assert_eq!(
            all.iter()
                .filter(|c| c.kind() == ClassKind::Offsuit)
                .count(),
            78
        );
        assert!(HandClass::from_index(169).is_none());
    }

    #[test]
    fn class_combos_partition_all_1326() {
        let mut seen = HashSet::new();
        for class in HandClass::all() {
            let combos = class.combos();
            assert_eq!(combos.len(), class.combo_count(), "{class}");
            for c in combos {
                assert_eq!(c.class(), class, "{c} in {class}");
                assert!(seen.insert(c), "{c} appears twice");
            }
        }
        assert_eq!(seen.len(), 1326);
    }

    #[test]
    fn text_round_trip() {
        for c in HandClass::all() {
            assert_eq!(c.to_string().parse::<HandClass>().unwrap(), c);
        }
        assert_eq!("AKs".parse::<HandClass>().unwrap().to_string(), "AKs");
        assert_eq!("72o".parse::<HandClass>().unwrap().combo_count(), 12);
    }

    #[test]
    fn rejects_ambiguous_or_wrong_text() {
        for bad in [
            "", "A", "AK", "KAs", "AAs", "AAo", "AKx", "AKss", "ak", "TT9", "1Ks",
        ] {
            assert!(bad.parse::<HandClass>().is_err(), "{bad:?}");
        }
    }
}
