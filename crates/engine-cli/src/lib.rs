//! Request handling, separated from I/O so it can be tested in-process.

use api_contract::{Message, Operation, Request};
use engine_core::{rng::RNG_ALGORITHM, EngineError, ErrorCode};

/// Engine version reported in `capabilities`.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Handle one request text. Returns the messages to write and the process exit code.
pub fn handle(input: &str) -> (Vec<Message>, i32) {
    match Request::parse(input).and_then(dispatch) {
        Ok(messages) => (messages, 0),
        Err(err) => {
            engine_core::logging::log(engine_core::logging::Level::Error, &err.to_string());
            let code = err.code.exit_code();
            (vec![Message::error(&err)], code)
        }
    }
}

fn dispatch(request: Request) -> Result<Vec<Message>, EngineError> {
    match request.operation {
        Operation::Capabilities => Ok(vec![Message::capabilities(ENGINE_VERSION, RNG_ALGORITHM)]),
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
    fn capabilities_succeeds() {
        let (msgs, code) = handle(r#"{"schema_version":"1.0","operation":"capabilities"}"#);
        assert_eq!(code, 0);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].kind, MessageKind::Capabilities);
    }

    #[test]
    fn unimplemented_operation_is_an_error_not_a_panic() {
        let (msgs, code) =
            handle(r#"{"schema_version":"1.0","operation":"solve","game":{},"configuration":{}}"#);
        assert_eq!(code, ErrorCode::UnsupportedConfiguration.exit_code());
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
