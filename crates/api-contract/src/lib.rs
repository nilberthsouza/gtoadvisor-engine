//! Contract 1.x types (`docs/API_CONTRACT.md`, `contract/v1/*.json`).
//!
//! M00 covers the envelope only: version negotiation, operations, `capabilities` and `error`
//! messages. `game` and `configuration` stay untyped until the solver milestones define them.

use engine_core::{EngineError, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
}

impl Message {
    /// Capabilities of this build. Only `capabilities` works at M00.
    pub fn capabilities(engine_version: &str, rng_algorithm: &str) -> Message {
        Message {
            schema_version: SCHEMA_VERSION.to_owned(),
            kind: MessageKind::Capabilities,
            capabilities: Some(Capabilities {
                engine_version: engine_version.to_owned(),
                supported_schema_versions: vec![SCHEMA_VERSION.to_owned()],
                operations: vec![Operation::Capabilities],
                variants: vec![],
                max_players: 0,
                rng_algorithm: rng_algorithm.to_owned(),
            }),
            error: None,
        }
    }

    /// An `error` message.
    pub fn error(err: &EngineError) -> Message {
        Message {
            schema_version: SCHEMA_VERSION.to_owned(),
            kind: MessageKind::Error,
            capabilities: None,
            error: Some(ErrorBody {
                code: err.code,
                message: err.message.clone(),
            }),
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
