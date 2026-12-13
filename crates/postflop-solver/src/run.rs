//! The solve loop: batches, a convergence target and a place to stop.
//!
//! Exploitability is measured at every batch boundary, and only there can the run stop, so a
//! stopped run still has a complete average strategy. Writing it to disk and resuming belong to
//! the job lifecycle (milestone 9).

use crate::solver::{CfrRun, Evaluation};
use crate::storage::Storage;
use std::ops::ControlFlow;

/// When to stop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Most iterations to run.
    pub iterations: u64,
    /// Iterations between two measurements (at least 1).
    pub batch: u64,
    /// Stop at the first boundary where exploitability is at most this percentage of the pot.
    pub target_percent_pot: Option<f64>,
}

/// Why the loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// All the iterations ran.
    Iterations,
    /// The target was met.
    TargetMet,
    /// The hook asked to stop before the end.
    Interrupted,
}

/// The end of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Iterations completed by the solver.
    pub iterations: u64,
    /// The last measurement.
    pub evaluation: Evaluation,
    /// Why it ended.
    pub stop: Stop,
}

impl<S: Storage> CfrRun<S> {
    /// Run until a limit is reached. `hook` sees every measurement with the number of iterations
    /// behind it, and can stop the run.
    pub fn solve<F>(&mut self, limits: Limits, mut hook: F) -> Report
    where
        F: FnMut(u64, &Evaluation) -> ControlFlow<()>,
    {
        let batch = limits.batch.max(1);
        let mut done = 0;
        loop {
            let step = batch.min(limits.iterations - done);
            self.run(step);
            done += step;
            let evaluation = self.evaluation();
            let met = limits
                .target_percent_pot
                .is_some_and(|t| evaluation.exploitability_pct_of_pot() <= t);
            let interrupted = hook(self.iterations(), &evaluation).is_break();
            let stop = if met {
                Stop::TargetMet
            } else if done >= limits.iterations {
                Stop::Iterations
            } else if interrupted {
                Stop::Interrupted
            } else {
                continue;
            };
            return Report {
                iterations: self.iterations(),
                evaluation,
                stop,
            };
        }
    }
}
