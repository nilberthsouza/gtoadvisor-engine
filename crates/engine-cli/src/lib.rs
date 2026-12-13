//! Request handling, separated from I/O so it can be tested in-process.

mod postflop;
mod postflop_solve;
mod solve;

pub use postflop::preset;

use api_contract::{Capabilities, Message, Operation, Request, SCHEMA_VERSION};
use engine_core::{rng::RNG_ALGORITHM, EngineError, ErrorCode};

/// Engine version reported in `capabilities`.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Handle one request text. Returns the messages to write and the process exit code.
pub fn handle(input: &str) -> (Vec<Message>, i32) {
    match Request::parse(input).and_then(|request| dispatch(&request, input)) {
        Ok(messages) => (messages, 0),
        Err(err) => {
            engine_core::logging::log(engine_core::logging::Level::Error, &err.to_string());
            let code = err.code.exit_code();
            (vec![Message::error(&err)], code)
        }
    }
}

fn capabilities() -> Message {
    Message::with_capabilities(Capabilities {
        engine_version: ENGINE_VERSION.to_owned(),
        supported_schema_versions: vec![SCHEMA_VERSION.to_owned()],
        operations: vec![Operation::Capabilities, Operation::Solve],
        variants: vec!["NLHE".to_owned()],
        max_players: 2,
        rng_algorithm: RNG_ALGORITHM.to_owned(),
        streets: ["preflop", "flop", "turn", "river"]
            .map(str::to_owned)
            .to_vec(),
        algorithms: vec!["cfr".to_owned(), "cfr_plus".to_owned(), "dcfr".to_owned()],
    })
}

fn dispatch(request: &Request, raw: &str) -> Result<Vec<Message>, EngineError> {
    match request.operation {
        Operation::Capabilities => Ok(vec![capabilities()]),
        Operation::Solve => solve::solve(request, raw),
        other => Err(EngineError::new(
            ErrorCode::UnsupportedConfiguration,
            format!("operation {other:?} is not implemented yet"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use api_contract::MessageKind;

    #[test]
    fn capabilities_succeeds_and_lists_what_works() {
        let (msgs, code) = handle(r#"{"schema_version":"1.0","operation":"capabilities"}"#);
        assert_eq!(code, 0);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].kind, MessageKind::Capabilities);
        let caps = msgs[0].capabilities.as_ref().unwrap();
        assert!(caps.operations.contains(&Operation::Solve));
        assert_eq!(
            (caps.max_players, caps.streets.clone()),
            (
                2,
                ["preflop", "flop", "turn", "river"]
                    .map(str::to_owned)
                    .to_vec()
            )
        );
    }

    #[test]
    fn unimplemented_operation_is_an_error_not_a_panic() {
        let (msgs, code) = handle(r#"{"schema_version":"1.0","operation":"status","job_id":"j1"}"#);
        assert_eq!(code, ErrorCode::UnsupportedConfiguration.exit_code());
        assert_eq!(msgs[0].kind, MessageKind::Error);
    }

    #[test]
    fn a_solve_with_empty_game_is_an_invalid_request() {
        let (msgs, code) =
            handle(r#"{"schema_version":"1.0","operation":"solve","game":{},"configuration":{}}"#);
        assert_eq!(code, ErrorCode::InvalidRequest.exit_code());
        assert_eq!(msgs[0].kind, MessageKind::Error);
    }

    #[test]
    fn bad_input_maps_to_exit_code() {
        let (msgs, code) = handle("nope");
        assert_eq!(code, ErrorCode::InvalidRequest.exit_code());
        assert_eq!(
            msgs[0].error.as_ref().unwrap().code,
            ErrorCode::InvalidRequest
        );
    }
}
