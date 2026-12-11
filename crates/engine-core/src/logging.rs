//! Minimal stderr logging. Stdout is reserved for contract messages (NDJSON), so nothing in the
//! engine may print there except the CLI's message writer.
//!
//! The level comes from `ENGINE_LOG` (`error`, `warn`, `info`, `debug`; default `warn`).

use std::io::Write;

/// Log severity, ordered from most to least severe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Failures.
    Error,
    /// Recoverable problems.
    Warn,
    /// Lifecycle information.
    Info,
    /// Detail for debugging.
    Debug,
}

impl Level {
    /// Parse a level name, case-insensitive.
    pub fn parse(s: &str) -> Option<Level> {
        match s.trim().to_ascii_lowercase().as_str() {
            "error" => Some(Level::Error),
            "warn" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" => Some(Level::Debug),
            _ => None,
        }
    }

    /// Upper-case label.
    pub const fn label(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
        }
    }
}

/// The configured maximum level.
pub fn max_level() -> Level {
    std::env::var("ENGINE_LOG")
        .ok()
        .and_then(|v| Level::parse(&v))
        .unwrap_or(Level::Warn)
}

/// Write one line to stderr if `level` is enabled.
pub fn log(level: Level, message: &str) {
    if level <= max_level() {
        let _ = writeln!(std::io::stderr(), "[{}] {}", level.label(), message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_levels() {
        assert_eq!(Level::parse("INFO"), Some(Level::Info));
        assert_eq!(Level::parse(" debug "), Some(Level::Debug));
        assert_eq!(Level::parse("loud"), None);
    }

    #[test]
    fn severity_order() {
        assert!(Level::Error < Level::Warn);
        assert!(Level::Warn < Level::Info);
        assert!(Level::Info < Level::Debug);
    }
}
