//! How the values of one decision node are stored: one slot per board, each a run of values.
//!
//! Arithmetic is always `f64`; a slot is read whole, updated and written back.

/// A number type a value can be stored in without scaling.
pub trait Real: Copy + Default + Send + Sync + 'static {
    /// Round to storage precision.
    fn of(value: f64) -> Self;
    /// Read back.
    fn get(self) -> f64;
}

impl Real for f32 {
    fn of(value: f64) -> Self {
        value as f32
    }
    fn get(self) -> f64 {
        f64::from(self)
    }
}

impl Real for f64 {
    fn of(value: f64) -> Self {
        value
    }
    fn get(self) -> f64 {
        self
    }
}

/// The values of one node. Slots are runs `start..start + length` that never overlap, and a slot
/// is always read and written with the same run.
pub trait Storage: Clone + Send + Sync {
    /// `values` zeros in `slots` slots.
    fn zeros(values: usize, slots: usize) -> Self;
    /// The values of one slot.
    fn load(&self, slot: usize, start: usize, length: usize) -> Vec<f64>;
    /// Replace the values of one slot.
    fn save(&mut self, slot: usize, start: usize, values: &[f64]);
    /// Memory held.
    fn bytes(&self) -> usize;
}

/// One number per value.
#[derive(Clone)]
pub struct Dense<R: Real>(Vec<R>);

impl<R: Real> Storage for Dense<R> {
    fn zeros(values: usize, _slots: usize) -> Self {
        Dense(vec![R::default(); values])
    }

    fn load(&self, _slot: usize, start: usize, length: usize) -> Vec<f64> {
        self.0[start..start + length]
            .iter()
            .map(|v| v.get())
            .collect()
    }

    fn save(&mut self, _slot: usize, start: usize, values: &[f64]) {
        for (stored, &value) in self.0[start..start + values.len()].iter_mut().zip(values) {
            *stored = R::of(value);
        }
    }

    fn bytes(&self) -> usize {
        self.0.len() * std::mem::size_of::<R>()
    }
}

/// 16 bits per value with one `f32` scale per slot: about half the memory of `f32`. Each value is
/// kept to within one part in 65,000 of the largest one in its slot.
#[derive(Clone)]
pub struct Scaled {
    values: Vec<i16>,
    scales: Vec<f32>,
}

const LIMIT: f64 = 32767.0;

impl Storage for Scaled {
    fn zeros(values: usize, slots: usize) -> Self {
        Scaled {
            values: vec![0; values],
            scales: vec![0.0; slots],
        }
    }

    fn load(&self, slot: usize, start: usize, length: usize) -> Vec<f64> {
        let step = f64::from(self.scales[slot]) / LIMIT;
        self.values[start..start + length]
            .iter()
            .map(|&v| f64::from(v) * step)
            .collect()
    }

    fn save(&mut self, slot: usize, start: usize, values: &[f64]) {
        let largest = values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        // Rounded up, so no value exceeds the limit after division.
        let mut scale = largest as f32;
        if f64::from(scale) < largest {
            scale = f32::from_bits(scale.to_bits() + 1);
        }
        self.scales[slot] = scale;
        let inverse = if scale > 0.0 {
            LIMIT / f64::from(scale)
        } else {
            0.0
        };
        for (stored, &value) in self.values[start..start + values.len()]
            .iter_mut()
            .zip(values)
        {
            *stored = (value * inverse).round() as i16;
        }
    }

    fn bytes(&self) -> usize {
        self.values.len() * 2 + self.scales.len() * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_values_stay_within_one_step_of_the_largest() {
        let values = [1.0e9, -3.5e8, 12.0, 0.0, -1.0e9, 0.25];
        let mut store = Scaled::zeros(12, 2);
        store.save(1, 6, &values);
        for (stored, value) in store.load(1, 6, 6).iter().zip(values) {
            assert!(
                (stored - value).abs() <= 1.0e9 / 65000.0,
                "{stored} {value}"
            );
        }
        assert!(store.load(0, 0, 6).iter().all(|&v| v == 0.0));
    }
}
