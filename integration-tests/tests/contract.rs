//! Contract examples and engine output agree with the JSON Schemas in contract/v1.
//!
//! This is a deliberately small structural check (required fields, enums, version pattern) done
//! with serde_json, so the build needs no schema-validator crate. Full JSON Schema validation can
//! run as a separate CI step with an external tool.

// Test helpers may unwrap: a panic is the failure signal here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value;
use std::path::PathBuf;

fn contract_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contract")
        .join(rel)
}

fn load(rel: &str) -> Value {
    let text = std::fs::read_to_string(contract_path(rel)).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn is_version_1x(v: &Value) -> bool {
    v.as_str()
        .and_then(|s| s.strip_prefix("1."))
        .is_some_and(|minor| !minor.is_empty() && minor.chars().all(|c| c.is_ascii_digit()))
}

fn enum_values(schema: &Value, path: &[&str]) -> Vec<String> {
    let mut node = schema;
    for key in path {
        node = &node[*key];
    }
    node["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn required(schema: &Value) -> Vec<String> {
    schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

/// Check a message against the parts of message.schema.json that matter for M00.
fn check_message(schema: &Value, msg: &Value) {
    for field in required(schema) {
        assert!(msg.get(&field).is_some(), "missing {field} in {msg}");
    }
    assert!(
        is_version_1x(&msg["schema_version"]),
        "bad version in {msg}"
    );
    let kinds = enum_values(schema, &["properties", "type"]);
    assert!(
        kinds.contains(&msg["type"].as_str().unwrap().to_owned()),
        "unknown type in {msg}"
    );
    if msg["type"] == "error" {
        let codes = enum_values(schema, &["properties", "error", "properties", "code"]);
        let code = msg["error"]["code"].as_str().unwrap().to_owned();
        assert!(codes.contains(&code), "code {code} is not in the schema");
        assert!(msg["error"]["message"].is_string());
    }
}

#[test]
fn solve_request_example_has_the_schema_required_fields() {
    let schema = load("v1/request.schema.json");
    let example = load("examples/solve.request.json");
    for field in required(&schema) {
        assert!(example.get(&field).is_some(), "missing {field}");
    }
    assert!(is_version_1x(&example["schema_version"]));
    let ops = enum_values(&schema, &["properties", "operation"]);
    assert!(ops.contains(&example["operation"].as_str().unwrap().to_owned()));
    // solve additionally needs game and configuration (allOf in the schema).
    assert!(example.get("game").is_some() && example.get("configuration").is_some());
}

#[test]
fn result_example_matches_message_schema() {
    let schema = load("v1/message.schema.json");
    check_message(&schema, &load("examples/result.message.json"));
}

#[test]
fn solve_request_example_is_accepted_by_the_parser() {
    let text = std::fs::read_to_string(contract_path("examples/solve.request.json")).unwrap();
    assert!(api_contract::Request::parse(&text).is_ok());
}

#[test]
fn every_error_code_is_in_the_schema() {
    let schema = load("v1/message.schema.json");
    let codes = enum_values(&schema, &["properties", "error", "properties", "code"]);
    for code in engine_core::ErrorCode::ALL {
        assert!(
            codes.contains(&code.as_str().to_owned()),
            "{code} missing from the schema"
        );
    }
    assert_eq!(codes.len(), engine_core::ErrorCode::ALL.len());
}

#[test]
fn cli_messages_match_message_schema() {
    let schema = load("v1/message.schema.json");
    let inputs = [
        r#"{"schema_version":"1.0","operation":"capabilities"}"#,
        r#"{"schema_version":"9.0","operation":"capabilities"}"#,
        "garbage",
    ];
    for input in inputs {
        let (messages, _code) = engine_cli::handle(input);
        assert!(!messages.is_empty());
        for m in messages {
            let value: Value = serde_json::from_str(&m.to_line().unwrap()).unwrap();
            check_message(&schema, &value);
        }
    }
}

#[test]
fn same_seed_gives_same_draws_across_crates() {
    use engine_core::EngineRng;
    let draw = || {
        let mut r = EngineRng::stream(42, "x");
        (0..16).map(|_| r.next_u64()).collect::<Vec<_>>()
    };
    assert_eq!(draw(), draw());
}
