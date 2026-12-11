//! One error type for the whole engine, mapped to the contract's error codes.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Error codes of contract 1.x (`docs/API_CONTRACT.md`). Serialised in SCREAMING_SNAKE_CASE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// Malformed or contradictory request.
    InvalidRequest,
    /// The request's major schema version is not supported.
    UnsupportedSchemaVersion,
    /// Valid request asking for something the engine does not support.
    UnsupportedConfiguration,
    /// No job with the given id.
    JobNotFound,
    /// A checkpoint failed its integrity check.
    CheckpointCorrupt,
    /// The configuration needs more memory than the budget allows.
    InsufficientMemory,
    /// A bug or unexpected failure inside the engine.
    Internal,
}

impl ErrorCode {
    /// Every code, in contract order.
    pub const ALL: [ErrorCode; 7] = [
        ErrorCode::InvalidRequest,
        ErrorCode::UnsupportedSchemaVersion,
        ErrorCode::UnsupportedConfiguration,
        ErrorCode::JobNotFound,
        ErrorCode::CheckpointCorrupt,
        ErrorCode::InsufficientMemory,
        ErrorCode::Internal,
    ];

    /// The code as written in the contract.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidRequest => "INVALID_REQUEST",
            ErrorCode::UnsupportedSchemaVersion => "UNSUPPORTED_SCHEMA_VERSION",
            ErrorCode::UnsupportedConfiguration => "UNSUPPORTED_CONFIGURATION",
            ErrorCode::JobNotFound => "JOB_NOT_FOUND",
            ErrorCode::CheckpointCorrupt => "CHECKPOINT_CORRUPT",
            ErrorCode::InsufficientMemory => "INSUFFICIENT_MEMORY",
            ErrorCode::Internal => "INTERNAL",
        }
    }

    /// Process exit code used by the CLI (0 is success; never reused).
    pub const fn exit_code(self) -> i32 {
        match self {
            ErrorCode::InvalidRequest => 2,
            ErrorCode::UnsupportedSchemaVersion => 3,
            ErrorCode::UnsupportedConfiguration => 4,
            ErrorCode::JobNotFound => 5,
            ErrorCode::CheckpointCorrupt => 6,
            ErrorCode::InsufficientMemory => 7,
            ErrorCode::Internal => 70,
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An engine error: a contract code plus a human-readable message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineError {
    /// Contract code.
    pub code: ErrorCode,
    /// Message for people; never parsed by clients.
    pub message: String,
}

impl EngineError {
    /// Build an error from a code and message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Shortcut for [`ErrorCode::InvalidRequest`].
    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidRequest, message)
    }

    /// Shortcut for [`ErrorCode::Internal`].
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for EngineError {}

/// Engine result alias.
pub type Result<T> = std::result::Result<T, EngineError>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn serialised_code_matches_contract_string() {
        for code in ErrorCode::ALL {
            let json = serde_json::to_string(&code).unwrap();
            assert_eq!(json, format!("\"{}\"", code.as_str()));
        }
    }

    #[test]
    fn codes_round_trip() {
        for code in ErrorCode::ALL {
            let back: ErrorCode =
                serde_json::from_str(&serde_json::to_string(&code).unwrap()).unwrap();
            assert_eq!(back, code);
        }
    }

    #[test]
    fn exit_codes_are_unique_and_nonzero() {
        let set: HashSet<i32> = ErrorCode::ALL.iter().map(|c| c.exit_code()).collect();
        assert_eq!(set.len(), ErrorCode::ALL.len());
        assert!(!set.contains(&0));
    }

    #[test]
    fn display_includes_code_and_message() {
        let e = EngineError::invalid_request("bad board");
        assert_eq!(e.to_string(), "INVALID_REQUEST: bad board");
    }

    #[test]
    fn error_round_trips() {
        let e = EngineError::new(ErrorCode::JobNotFound, "job-9");
        let back: EngineError = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }
}
