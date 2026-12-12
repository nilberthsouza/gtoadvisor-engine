//! The `solve` operation end to end: request text in, contract messages out.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use engine_core::ErrorCode;
use serde_json::{json, Value};

fn base() -> Value {
    json!({
        "schema_version": "1.0",
        "operation": "solve",
        "game": {"variant": "NLHE", "format": "cash", "players": 2,
                 "effective_stack": 10, "small_blind": 0.5, "ante": 0},
        "configuration": {
            "street": "preflop", "board": [], "iterations": 60, "batch_size": 20, "seed": 7,
            "algorithm": "cfr_plus", "equity_samples": 20,
            "target_exploitability_percent_pot": 50,
            "ranges": {
                "BTN": {"AA": 1, "KK": 1, "AKs": 1, "72o": 1, "32o": 1},
                "BB": {"AA": 1, "KK": 1, "AKs": 1, "72o": 1, "32o": 1}
            },
            "betting": {"sizes": [["all_in"]], "max_aggressions": 4, "always_all_in": false,
                        "all_in_stack_fraction": null, "allow_open_limp": false},
            "leaf_model": {"name": "equity_realisation", "realisation": [1, 1]}
        }
    })
}

fn run(request: &Value) -> (Vec<Value>, i32) {
    let (messages, code) = engine_cli::handle(&request.to_string());
    let values = messages
        .iter()
        .map(|m| serde_json::from_str(&m.to_line().unwrap()).unwrap())
        .collect();
    (values, code)
}

fn error_code(request: &Value) -> String {
    let (messages, code) = run(request);
    assert_ne!(code, 0, "{request}");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["type"], "error");
    messages[0]["error"]["code"].as_str().unwrap().to_owned()
}

fn with(mutate: impl FnOnce(&mut Value)) -> Value {
    let mut request = base();
    mutate(&mut request);
    request
}

#[test]
fn a_preflop_solve_reports_accepted_progress_then_result() {
    let (messages, code) = run(&base());
    assert_eq!(code, 0);
    let kinds: Vec<&str> = messages
        .iter()
        .map(|m| m["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["accepted", "progress", "progress", "progress", "result"]
    );
    let done: Vec<u64> = messages[1..4]
        .iter()
        .map(|m| m["progress"]["iterations_done"].as_u64().unwrap())
        .collect();
    assert_eq!(done, [20, 40, 60]);
    let job = messages[0]["job_id"].as_str().unwrap();
    assert!(messages.iter().all(|m| m["job_id"] == job));
}

#[test]
fn the_result_carries_everything_the_schema_requires() {
    let (messages, _) = run(&base());
    let result = messages.last().unwrap();
    for field in [
        "job_id",
        "status",
        "solution_id",
        "metadata",
        "strategies",
        "warnings",
    ] {
        assert!(result.get(field).is_some(), "missing {field}");
    }
    assert_eq!(result["status"], "completed");
    let meta = &result["metadata"];
    for field in [
        "algorithm",
        "algorithm_version",
        "iterations",
        "seed",
        "computation_time_ms",
        "convergence",
    ] {
        assert!(meta.get(field).is_some(), "missing metadata.{field}");
    }
    assert_eq!(
        (meta["algorithm"].as_str(), meta["iterations"].as_u64()),
        (Some("cfr_plus"), Some(60))
    );
    assert_eq!(meta["seed"], 7);
    assert_eq!(meta["leaf_model"]["name"], "equity_realisation");
    assert_eq!(meta["equity"]["samples_per_pair"], 20);
    let status = meta["convergence"]["status"].as_str().unwrap();
    assert!(["converged", "not_converged"].contains(&status), "{status}");
    assert!(meta["convergence"]["exploitability_bb"].as_f64().unwrap() >= 0.0);
    let values: Vec<f64> = meta["values_bb"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert!((values[0] + values[1]).abs() < 1e-9, "zero-sum: {values:?}");
    assert!(!result["warnings"].as_array().unwrap().is_empty());
}

#[test]
fn strategies_list_every_decision_with_normalised_frequencies() {
    let (messages, _) = run(&base());
    let strategies = messages.last().unwrap()["strategies"]
        .as_array()
        .unwrap()
        .clone();
    // Jam or fold: the button decides, then the big blind answers a jam.
    assert_eq!(strategies.len(), 2);
    assert_eq!(strategies[0]["player"], "BTN");
    assert_eq!(strategies[0]["actions"], json!(["fold", "raise:10"]));
    assert_eq!(strategies[0]["path"], json!([]));
    assert_eq!(strategies[1]["player"], "BB");
    assert_eq!(strategies[1]["actions"], json!(["fold", "call"]));
    assert_eq!(strategies[1]["path"], json!(["raise:10"]));
    for node in &strategies {
        let frequencies = node["frequencies"].as_object().unwrap();
        let mut classes: Vec<&str> = frequencies.keys().map(String::as_str).collect();
        classes.sort_unstable();
        assert_eq!(
            classes,
            ["32o", "72o", "AA", "AKs", "KK"],
            "only classes in the range"
        );
        for (class, probs) in frequencies {
            let sum: f64 = probs
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_f64().unwrap())
                .sum();
            assert!((sum - 1.0).abs() < 1e-6, "{class}: {sum}");
        }
    }
}

#[test]
fn the_same_request_gives_the_same_result_apart_from_the_clock() {
    let strip = |mut m: Value| {
        m["metadata"]["computation_time_ms"] = json!(0);
        m
    };
    let (a, _) = run(&base());
    let (b, _) = run(&base());
    assert_eq!(
        strip(a.last().unwrap().clone()),
        strip(b.last().unwrap().clone())
    );
    let other = with(|r| r["configuration"]["seed"] = json!(8));
    let (c, _) = run(&other);
    assert_ne!(a[0]["job_id"], c[0]["job_id"]);
}

#[test]
fn batch_size_changes_reporting_not_the_result() {
    let strip = |mut m: Value| {
        m["metadata"]["computation_time_ms"] = json!(0);
        m["job_id"] = json!("");
        m["solution_id"] = json!("");
        m
    };
    let (a, _) = run(&base());
    let (b, _) = run(&with(|r| r["configuration"]["batch_size"] = json!(60)));
    assert_eq!(b.len(), 3, "accepted, one progress, result");
    assert_eq!(
        strip(a.last().unwrap().clone()),
        strip(b.last().unwrap().clone())
    );
}

#[test]
fn no_target_means_unknown_convergence() {
    let request = with(|r| {
        r["configuration"]
            .as_object_mut()
            .unwrap()
            .remove("target_exploitability_percent_pot");
    });
    let (messages, _) = run(&request);
    assert_eq!(
        messages.last().unwrap()["metadata"]["convergence"]["status"],
        "unknown"
    );
}

#[test]
fn unsupported_configurations_are_refused_with_the_right_code() {
    let unsupported = ErrorCode::UnsupportedConfiguration.as_str();
    let cases: Vec<(&str, Value)> = vec![
        (
            "rake",
            with(|r| {
                r["game"]["rake"] = json!({"percent": 5, "cap": null, "no_flop_no_drop": false})
            }),
        ),
        ("three players", with(|r| r["game"]["players"] = json!(3))),
        (
            "flop",
            with(|r| r["configuration"]["street"] = json!("flop")),
        ),
        ("mtt", with(|r| r["game"]["format"] = json!("mtt"))),
        (
            "realisation",
            with(|r| r["configuration"]["leaf_model"]["realisation"] = json!([0.9, 1])),
        ),
        (
            "class weights",
            with(|r| r["configuration"]["ranges"]["BTN"] = json!({"AKs": 1, "AsKs": 0.5})),
        ),
    ];
    for (name, request) in cases {
        assert_eq!(error_code(&request), unsupported, "{name}");
    }
}

#[test]
fn bad_requests_are_invalid_not_unsupported() {
    let invalid = ErrorCode::InvalidRequest.as_str();
    let cases: Vec<(&str, Value)> = vec![
        (
            "no algorithm",
            with(|r| {
                r["configuration"]
                    .as_object_mut()
                    .unwrap()
                    .remove("algorithm");
            }),
        ),
        (
            "unknown algorithm",
            with(|r| r["configuration"]["algorithm"] = json!("magic")),
        ),
        (
            "no betting",
            with(|r| {
                r["configuration"]
                    .as_object_mut()
                    .unwrap()
                    .remove("betting");
            }),
        ),
        (
            "no leaf model",
            with(|r| {
                r["configuration"]
                    .as_object_mut()
                    .unwrap()
                    .remove("leaf_model");
            }),
        ),
        (
            "no small blind",
            with(|r| {
                r["game"].as_object_mut().unwrap().remove("small_blind");
            }),
        ),
        (
            "no equity samples",
            with(|r| {
                r["configuration"]
                    .as_object_mut()
                    .unwrap()
                    .remove("equity_samples");
            }),
        ),
        (
            "zero iterations",
            with(|r| r["configuration"]["iterations"] = json!(0)),
        ),
        (
            "rake flag missing",
            with(|r| r["game"]["rake"] = json!({"percent": 5})),
        ),
        (
            "board on preflop",
            with(|r| r["configuration"]["board"] = json!(["As", "Kd", "7h"])),
        ),
        (
            "four decimals",
            with(|r| r["game"]["effective_stack"] = json!(10.0001)),
        ),
        (
            "max aggressions 0",
            with(|r| r["configuration"]["betting"]["max_aggressions"] = json!(0)),
        ),
        (
            "missing range",
            with(|r| {
                r["configuration"]["ranges"]
                    .as_object_mut()
                    .unwrap()
                    .remove("BB");
            }),
        ),
        (
            "stranger in ranges",
            with(|r| r["configuration"]["ranges"]["UTG"] = json!({"AA": 1})),
        ),
        (
            "bad hand",
            with(|r| r["configuration"]["ranges"]["BTN"] = json!({"ZZ": 1})),
        ),
        (
            "empty range",
            with(|r| r["configuration"]["ranges"]["BTN"] = json!({})),
        ),
    ];
    for (name, request) in cases {
        assert_eq!(error_code(&request), invalid, "{name}");
    }
}

#[test]
fn capabilities_describe_what_can_be_solved() {
    let (messages, code) = run(&json!({"schema_version": "1.0", "operation": "capabilities"}));
    assert_eq!(code, 0);
    let caps = &messages[0]["capabilities"];
    assert!(caps["operations"]
        .as_array()
        .unwrap()
        .contains(&json!("solve")));
    assert_eq!(
        (caps["max_players"].as_u64(), &caps["streets"]),
        (Some(2), &json!(["preflop"]))
    );
    assert_eq!(caps["algorithms"], json!(["cfr", "cfr_plus", "dcfr"]));
}

#[test]
fn the_published_preflop_example_solves() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contract")
        .join("examples")
        .join("solve.preflop.request.json");
    let text = std::fs::read_to_string(path).unwrap();
    let (messages, code) = engine_cli::handle(&text);
    assert_eq!(
        code,
        0,
        "{:?}",
        messages.last().and_then(|m| m.error.clone())
    );
    assert_eq!(
        messages.last().unwrap().kind,
        api_contract::MessageKind::Result
    );
}
