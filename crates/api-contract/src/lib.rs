//! Contract 1.x types (`docs/API_CONTRACT.md`, `contract/v1/*.json`).
//!
//! The envelope (version negotiation, operations, messages) lives here, and the typed `solve`
//! request in [`solve`]. `Request` keeps `game` and `configuration` as raw JSON so a newer minor
//! version with extra fields still parses; [`parse_solve`] types them on demand.

mod postflop;
mod solve;

use engine_core::{EngineError, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use postflop::{
    parse_postflop, BatchSpec, BoardSet, CardBuckets, NodeRequest, PostflopBetting,
    PostflopConfiguration, PostflopGame, PostflopRake, PostflopRanges, PostflopStreet, Sweep,
};
pub use solve::{
    parse_solve, BettingSpec, GameSpec, LeafModelSpec, RakeSpec, SizeSpec, SolveConfiguration,
};

/// Contract version this build writes.
pub const SCHEMA_VERSION: &str = "1.0";
/// Major version this build understands. Minor versions only add optional fields.
pub const SUPPORTED_MAJOR: u32 = 1;

/// Parse `"MAJOR.MINOR"`.
pub fn parse_schema_version(s: &str) -> Result<(u32, u32)> {
    let bad = || EngineError::invalid_request(format!("malformed schema_version {s:?}"));
    let (major, minor) = s.split_once('.').ok_or_else(bad)?;
    let major: u32 = major.parse().map_err(|_| bad())?;
    let minor: u32 = minor.parse().map_err(|_| bad())?;
    Ok((major, minor))
}

/// Operations a client can request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    /// Describe what the engine supports.
    Capabilities,
    /// Create a job.
    Solve,
    /// Ask for a job's state.
    Status,
    /// Pause a job.
    Pause,
    /// Resume a paused job.
    Resume,
    /// Cancel a job.
    Cancel,
}

/// A request from a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// `"MAJOR.MINOR"`.
    pub schema_version: String,
    /// What to do.
    pub operation: Operation,
    /// Job addressed by status/pause/resume/cancel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// Game description (solve only). Typed in a later milestone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Value>,
    /// Solve configuration. Typed in a later milestone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<Value>,
}

impl Request {
    /// Parse and validate a request from JSON text.
    ///
    /// Order matters: the version is checked before the rest of the shape so a future major
    /// version is reported as `UNSUPPORTED_SCHEMA_VERSION`, not as an invalid request.
    pub fn parse(text: &str) -> Result<Request> {
        let value: Value = serde_json::from_str(text)
            .map_err(|e| EngineError::invalid_request(format!("not valid JSON: {e}")))?;
        let version = value
            .get("schema_version")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::invalid_request("missing schema_version"))?;
        let (major, _minor) = parse_schema_version(version)?;
        if major != SUPPORTED_MAJOR {
            return Err(EngineError::new(
                ErrorCode::UnsupportedSchemaVersion,
                format!(
                    "schema major version {major} is not supported (supported: {SUPPORTED_MAJOR})"
                ),
            ));
        }
        let req: Request = serde_json::from_value(value)
            .map_err(|e| EngineError::invalid_request(format!("invalid request: {e}")))?;
        req.validate()?;
        Ok(req)
    }

    fn validate(&self) -> Result<()> {
        match self.operation {
            Operation::Solve => {
                if self.game.is_none() || self.configuration.is_none() {
                    return Err(EngineError::invalid_request(
                        "solve requires game and configuration",
                    ));
                }
            }
            Operation::Status | Operation::Pause | Operation::Resume | Operation::Cancel => {
                if self.job_id.as_deref().unwrap_or("").is_empty() {
                    return Err(EngineError::invalid_request("job_id is required"));
                }
            }
            Operation::Capabilities => {}
        }
        Ok(())
    }
}

/// Message kinds the engine can emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageKind {
    /// Reply to `capabilities`.
    Capabilities,
    /// A job was created.
    Accepted,
    /// Progress update.
    Progress,
    /// Job status.
    Status,
    /// Result, completed or partial.
    Result,
    /// Failure.
    Error,
    /// Size of a spot, answer to a dry run.
    Estimate,
}

/// Body of an `error` message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// Contract error code.
    pub code: ErrorCode,
    /// Human-readable message.
    pub message: String,
}

/// What this engine build supports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Engine crate version.
    pub engine_version: String,
    /// Contract versions understood.
    pub supported_schema_versions: Vec<String>,
    /// Operations that work today.
    pub operations: Vec<Operation>,
    /// Game variants.
    pub variants: Vec<String>,
    /// Largest player count that can be solved (0 while nothing can be solved).
    pub max_players: u8,
    /// RNG algorithm identifier, for reproducibility records.
    pub rng_algorithm: String,
    /// Streets that can be solved.
    #[serde(default)]
    pub streets: Vec<String>,
    /// Solver algorithms (`configuration.algorithm`).
    #[serde(default)]
    pub algorithms: Vec<String>,
}

/// Job states of the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    /// Created.
    Created,
    /// Request being validated.
    Validating,
    /// Waiting to run.
    Queued,
    /// Running.
    Running,
    /// Paused.
    Paused,
    /// Checkpoint written.
    Checkpointed,
    /// Finished.
    Completed,
    /// Stopped early with a usable partial result.
    Partial,
    /// Cancelled.
    Cancelled,
    /// Failed.
    Failed,
}

/// Progress of a running job.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Iterations finished.
    pub iterations_done: u64,
    /// Iterations requested.
    pub iterations_total: u64,
    /// Exploitability measured at this point, as a percentage of the pot (postflop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploitability_percent_pot: Option<f64>,
    /// The same in bb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploitability_bb: Option<f64>,
}

/// Whether a result met its convergence target. Independent of the job status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConvergenceStatus {
    /// The target was met.
    Converged,
    /// The target was not met.
    NotConverged,
    /// No target was requested or none can be measured.
    Unknown,
}

/// Convergence of a result, judged by exploitability only.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Convergence {
    /// Outcome.
    pub status: ConvergenceStatus,
    /// Exploitability as a percentage of the pot at the first decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploitability_percent_pot: Option<f64>,
    /// Exploitability in bb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exploitability_bb: Option<f64>,
}

/// Reproducibility record of a result: what produced it and how far it got.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    /// Algorithm name.
    pub algorithm: String,
    /// Version of that implementation.
    pub algorithm_version: String,
    /// Iterations run.
    pub iterations: u64,
    /// Seed used.
    pub seed: u64,
    /// Wall time in milliseconds.
    pub computation_time_ms: u64,
    /// Convergence.
    pub convergence: Convergence,
    /// How leaves that continue to the flop were valued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_model: Option<Value>,
    /// Equity estimation: samples per pair, seed, largest standard error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equity: Option<Value>,
    /// Expected payoff of each player in bb under the solved strategies, in tree order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values_bb: Option<Vec<f64>>,
    /// What the result covers: run-outs solved and nodes listed (postflop).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Value>,
}

/// A message from the engine. Serialised as one JSON line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Contract version written.
    pub schema_version: String,
    /// Kind of message.
    #[serde(rename = "type")]
    pub kind: MessageKind,
    /// Present for `capabilities`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Capabilities>,
    /// Present for `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
    /// Job the message is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// Job status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<JobStatus>,
    /// Present for `progress`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// Present for `result`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution_id: Option<String>,
    /// Present for `result`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    /// Present for `result`: one entry per decision node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategies: Option<Vec<Value>>,
    /// Present for `result`: what a reader must not over-trust.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<String>>,
    /// Present for `estimate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Value>,
    /// Which item of a batch the message is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Value>,
}

impl Message {
    /// A message of `kind` with every optional part empty.
    pub fn new(kind: MessageKind) -> Message {
        Message {
            schema_version: SCHEMA_VERSION.to_owned(),
            kind,
            capabilities: None,
            error: None,
            job_id: None,
            status: None,
            progress: None,
            solution_id: None,
            metadata: None,
            strategies: None,
            warnings: None,
            estimate: None,
            item: None,
        }
    }

    /// Capabilities of this build with nothing solvable; engines overwrite the details.
    pub fn capabilities(engine_version: &str, rng_algorithm: &str) -> Message {
        Message {
            capabilities: Some(Capabilities {
                engine_version: engine_version.to_owned(),
                supported_schema_versions: vec![SCHEMA_VERSION.to_owned()],
                operations: vec![Operation::Capabilities],
                variants: vec![],
                max_players: 0,
                rng_algorithm: rng_algorithm.to_owned(),
                streets: vec![],
                algorithms: vec![],
            }),
            ..Message::new(MessageKind::Capabilities)
        }
    }

    /// A `capabilities` message with the given description.
    pub fn with_capabilities(capabilities: Capabilities) -> Message {
        Message {
            capabilities: Some(capabilities),
            ..Message::new(MessageKind::Capabilities)
        }
    }

    /// An `accepted` message: the job exists.
    pub fn accepted(job_id: &str) -> Message {
        Message {
            job_id: Some(job_id.to_owned()),
            status: Some(JobStatus::Running),
            ..Message::new(MessageKind::Accepted)
        }
    }

    /// An `estimate` message.
    pub fn estimate(body: Value) -> Message {
        Message {
            estimate: Some(body),
            ..Message::new(MessageKind::Estimate)
        }
    }

    /// A `progress` message.
    pub fn progress(job_id: &str, done: u64, total: u64) -> Message {
        Message {
            job_id: Some(job_id.to_owned()),
            status: Some(JobStatus::Running),
            progress: Some(Progress {
                iterations_done: done,
                iterations_total: total,
                exploitability_percent_pot: None,
                exploitability_bb: None,
            }),
            ..Message::new(MessageKind::Progress)
        }
    }

    /// A completed `result`.
    pub fn result(
        job_id: &str,
        solution_id: &str,
        metadata: Metadata,
        strategies: Vec<Value>,
        warnings: Vec<String>,
    ) -> Message {
        Message {
            job_id: Some(job_id.to_owned()),
            status: Some(JobStatus::Completed),
            solution_id: Some(solution_id.to_owned()),
            metadata: Some(metadata),
            strategies: Some(strategies),
            warnings: Some(warnings),
            ..Message::new(MessageKind::Result)
        }
    }

    /// An `error` message.
    pub fn error(err: &EngineError) -> Message {
        Message {
            error: Some(ErrorBody {
                code: err.code,
                message: err.message.clone(),
            }),
            ..Message::new(MessageKind::Error)
        }
    }

    /// One line of NDJSON, without the trailing newline.
    pub fn to_line(&self) -> Result<String> {
        serde_json::to_string(self)
            .map_err(|e| EngineError::internal(format!("cannot serialise message: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLVE: &str =
        r#"{"schema_version":"1.0","operation":"solve","game":{},"configuration":{}}"#;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_schema_version("1.0").unwrap(), (1, 0));
        assert_eq!(parse_schema_version("1.12").unwrap(), (1, 12));
        for bad in ["1", "a.b", "1.", ".1", "", "1.0.0"] {
            assert_eq!(
                parse_schema_version(bad).unwrap_err().code,
                ErrorCode::InvalidRequest,
                "{bad}"
            );
        }
    }

    #[test]
    fn unknown_major_is_rejected_before_shape_checks() {
        let e =
            Request::parse(r#"{"schema_version":"2.0","operation":"totally-new"}"#).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnsupportedSchemaVersion);
    }

    #[test]
    fn newer_minor_with_extra_fields_is_accepted() {
        let r = Request::parse(
            r#"{"schema_version":"1.9","operation":"capabilities","future_field":{"x":1}}"#,
        )
        .unwrap();
        assert_eq!(r.operation, Operation::Capabilities);
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(
            Request::parse("not json").unwrap_err().code,
            ErrorCode::InvalidRequest
        );
        assert_eq!(
            Request::parse("{}").unwrap_err().code,
            ErrorCode::InvalidRequest
        );
        assert_eq!(
            Request::parse(r#"{"schema_version":"1.0","operation":"dance"}"#)
                .unwrap_err()
                .code,
            ErrorCode::InvalidRequest
        );
    }

    #[test]
    fn solve_needs_game_and_configuration() {
        assert!(Request::parse(SOLVE).is_ok());
        let e = Request::parse(r#"{"schema_version":"1.0","operation":"solve"}"#).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidRequest);
    }

    #[test]
    fn job_operations_need_job_id() {
        for op in ["status", "pause", "resume", "cancel"] {
            let no_id = format!(r#"{{"schema_version":"1.0","operation":"{op}"}}"#);
            assert_eq!(
                Request::parse(&no_id).unwrap_err().code,
                ErrorCode::InvalidRequest,
                "{op}"
            );
            let empty = format!(r#"{{"schema_version":"1.0","operation":"{op}","job_id":""}}"#);
            assert_eq!(
                Request::parse(&empty).unwrap_err().code,
                ErrorCode::InvalidRequest,
                "{op}"
            );
            let ok = format!(r#"{{"schema_version":"1.0","operation":"{op}","job_id":"j1"}}"#);
            assert!(Request::parse(&ok).is_ok(), "{op}");
        }
    }

    #[test]
    fn request_round_trips() {
        let r = Request::parse(SOLVE).unwrap();
        let back: Request = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn message_round_trips_and_is_one_line() {
        let msgs = [
            Message::capabilities("0.1.0", "test/1"),
            Message::error(&EngineError::new(ErrorCode::JobNotFound, "j9")),
        ];
        for m in msgs {
            let line = m.to_line().unwrap();
            assert!(!line.contains('\n'));
            let back: Message = serde_json::from_str(&line).unwrap();
            assert_eq!(back, m);
        }
    }

    #[test]
    fn error_message_carries_code_string() {
        let line = Message::error(&EngineError::new(ErrorCode::InsufficientMemory, "m"))
            .to_line()
            .unwrap();
        assert!(line.contains(r#""code":"INSUFFICIENT_MEMORY""#));
        assert!(line.contains(r#""type":"error""#));
    }
}
