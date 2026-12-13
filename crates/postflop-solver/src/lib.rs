//! Heads-up postflop solving.
//!
//! CFR runs over two trees at once: the betting tree of `game-tree` and the tree of run-outs
//! built here. One pass carries a vector with one value per hand, so all hands of a range are
//! updated together. Turn and river cards that differ only by a renaming of suits are solved once.
//! Regrets and strategy sums are stored as `f32` (arithmetic stays in `f64`), grouped in one block
//! per turn card (starting on the flop), so a later version can move blocks out of memory.
//!
//! Convergence is judged only by the exploitability of the average strategy. With rake the game is
//! general-sum: the exploitability is still exact, but CFR has no guarantee of reducing it.

mod boards;
mod extract;
mod parallel;
mod run;
mod solver;
mod storage;

pub use extract::NodeStrategy;
pub use run::{Limits, Report, Stop};
pub use solver::{Buckets, CfrRun, CompactSolver, Evaluation, PostflopSolver, PreciseSolver};
pub use storage::{Dense, Real, Scaled, Storage};
