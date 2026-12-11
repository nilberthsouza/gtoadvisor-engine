//! Shared foundation: contract error codes, stderr logging and a deterministic RNG.
//!
//! This crate has no poker knowledge and no dependency on other engine crates.

pub mod error;
pub mod logging;
pub mod rng;

pub use error::{EngineError, ErrorCode, Result};
pub use rng::EngineRng;
