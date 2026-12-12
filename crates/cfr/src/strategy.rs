//! A behavioural strategy: action probabilities per information set.

use std::collections::BTreeMap;

/// Probabilities per information set key. Sorted by key, so iteration order is deterministic.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Strategy {
    probs: BTreeMap<String, Vec<f64>>,
}

impl Strategy {
    /// The empty strategy: every information set plays uniformly.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the probabilities of one information set.
    pub fn insert(&mut self, key: String, probabilities: Vec<f64>) {
        self.probs.insert(key, probabilities);
    }

    /// Probabilities stored for `key`, if any.
    pub fn get(&self, key: &str) -> Option<&[f64]> {
        self.probs.get(key).map(Vec::as_slice)
    }

    /// Probabilities for `key` over `actions` actions; uniform when the set is not stored.
    pub fn probabilities(&self, key: &str, actions: usize) -> Vec<f64> {
        match self.probs.get(key) {
            Some(p) if p.len() == actions => p.clone(),
            _ => vec![1.0 / actions.max(1) as f64; actions],
        }
    }

    /// Number of stored information sets.
    pub fn len(&self) -> usize {
        self.probs.len()
    }

    /// True when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.probs.is_empty()
    }

    /// Stored information sets in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<f64>)> {
        self.probs.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sets_are_uniform() {
        let s = Strategy::new();
        assert_eq!(s.probabilities("x", 4), vec![0.25; 4]);
        assert!(s.is_empty());
    }

    #[test]
    fn stored_sets_are_returned_and_wrong_sizes_fall_back() {
        let mut s = Strategy::new();
        s.insert("a".into(), vec![0.7, 0.3]);
        assert_eq!(s.probabilities("a", 2), vec![0.7, 0.3]);
        assert_eq!(s.probabilities("a", 3), vec![1.0 / 3.0; 3]);
        assert_eq!(s.get("a"), Some(&[0.7, 0.3][..]));
        assert_eq!(s.len(), 1);
    }
}
