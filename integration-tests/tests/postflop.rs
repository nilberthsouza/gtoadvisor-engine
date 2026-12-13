//! Postflop dry run end to end: validation, canonical hash, size estimate and presets.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{json, Value};

fn betting() -> Value {
    json!({"sizes": [[{"pot_fraction": 0.5}]], "max_aggressions": 1,
           "always_all_in": false, "all_in_stack_fraction": null})
}

fn street() -> Value {
    json!({"oop": betting(), "ip": betting(), "allow_donk": true,
           "merge_tolerance": null, "all_in_below_spr": null})
}

fn base() -> Value {
    json!({
        "schema_version": "1.0",
        "operation": "solve",
        "game": {"variant": "NLHE", "format": "cash", "players": 2, "pot": 10,
                 "effective_stack": 100, "rake": {"percent": 0, "cap": null}},
        "configuration": {
            "dry_run": true, "street": "river",
            "board": ["As", "7d", "2c", "9h", "3s"],
            "oop_position": "BB", "ip_position": "BTN", "previous_aggressor": null,
            "streets": [street()],
            "ranges": {"oop": {"QQ": 1}, "ip": {"KK": 1}},
            "max_nodes": 100_000, "memory_budget_mb": 100
        }
    })
}

fn with(mutate: impl FnOnce(&mut Value)) -> Value {
    let mut request = base();
    mutate(&mut request);
    request
}

fn estimate_of(request: &Value) -> Value {
    let (messages, code) = engine_cli::handle(&request.to_string());
    let line: Value = serde_json::from_str(&messages[0].to_line().unwrap()).unwrap();
    assert_eq!(code, 0, "{line}");
    assert_eq!(line["type"], "estimate");
    line["estimate"].clone()
}

fn error_of(request: &Value) -> String {
    let (messages, code) = engine_cli::handle(&request.to_string());
    let line: Value = serde_json::from_str(&messages[0].to_line().unwrap()).unwrap();
    assert_ne!(code, 0, "{request}");
    line["error"]["code"].as_str().unwrap().to_owned()
}

#[test]
fn a_river_spot_is_sized_by_hand() {
    let e = estimate_of(&base());
    // 4 decisions with 2 actions each, 6 combos per player, one board.
    assert_eq!((&e["nodes"], &e["decision_nodes"]), (&json!(9), &json!(4)));
    assert_eq!(e["boards"], json!([1]));
    assert_eq!(e["information_sets"], json!(24));
    assert_eq!(e["memory_bytes"], json!(24 * 2 * 16));
    assert_eq!(e["spr"], json!(10.0));
    assert_eq!(e["texture"], json!({"suits": "rainbow", "paired": false}));
}

#[test]
fn isomorphism_shrinks_the_boards() {
    let e = estimate_of(&with(|r| {
        r["configuration"]["street"] = json!("turn");
        r["configuration"]["board"] = json!(["As", "7s", "2s", "9s"]);
        r["configuration"]["streets"] = json!([street(), street()]);
    }));
    // 9 spades left stay apart; clubs, diamonds and hearts collapse rank by rank.
    assert_eq!(e["boards"], json!([1, 22]));
    assert_eq!(e["boards_without_isomorphism"], json!([1, 48]));
}

#[test]
fn the_hash_ignores_how_the_spot_is_written() {
    let hash = |r: &Value| estimate_of(r)["config_hash"].clone();
    let original = hash(&base());
    let reordered = with(|r| {
        r["configuration"]["board"] = json!(["2c", "As", "7d", "9h", "3s"]);
        r["configuration"]["ranges"]["oop"] = json!({"QsQh": 1, "QsQd": 1, "QsQc": 1,
                                                     "QhQd": 1, "QhQc": 1, "QdQc": 1});
        r["game"].as_object_mut().unwrap().remove("effective_stack");
        r["game"]["spr"] = json!(10);
        r["configuration"]["max_nodes"] = json!(5000);
    });
    assert_eq!(hash(&reordered), original);
    let other = with(|r| r["game"]["pot"] = json!(11));
    assert_ne!(hash(&other), original);
    // The turn and river cards are not interchangeable.
    let swapped = with(|r| r["configuration"]["board"] = json!(["As", "7d", "2c", "3s", "9h"]));
    assert_ne!(hash(&swapped), original);
}

#[test]
fn bad_spots_are_refused_with_the_right_code() {
    let invalid = [
        with(|r| r["configuration"]["extra"] = json!(1)),
        with(|r| r["game"]["extra"] = json!(1)),
        with(|r| {
            r["configuration"]
                .as_object_mut()
                .unwrap()
                .remove("previous_aggressor");
        }),
        with(|r| r["game"]["spr"] = json!(3)),
        with(|r| {
            r["game"].as_object_mut().unwrap().remove("effective_stack");
        }),
        with(|r| r["configuration"]["board"] = json!(["As", "As", "2c", "9h", "3s"])),
        with(|r| r["configuration"]["ranges"]["oop"] = json!({"AsAd": 1})),
    ];
    for request in &invalid {
        assert_eq!(error_of(request), "INVALID_REQUEST", "{request}");
    }
    let unsupported = [
        with(|r| r["game"]["players"] = json!(3)),
        with(|r| r["configuration"]["dry_run"] = json!(false)),
        with(|r| r["configuration"]["max_nodes"] = json!(3)),
    ];
    for request in &unsupported {
        assert_eq!(error_of(request), "UNSUPPORTED_CONFIGURATION", "{request}");
    }
    let big = with(|r| r["configuration"]["memory_budget_mb"] = json!(0));
    assert_eq!(error_of(&big), "INSUFFICIENT_MEMORY");
}

#[test]
fn a_preset_expands_into_a_spot_that_is_accepted() {
    let preset = engine_cli::preset("standard", "srp", "100").unwrap();
    assert_eq!(preset["game"]["pot"], json!(5.5));
    let request = with(|r| {
        r["game"]["pot"] = preset["game"]["pot"].clone();
        r["game"]["effective_stack"] = preset["game"]["effective_stack"].clone();
        for (key, value) in preset["configuration"].as_object().unwrap() {
            r["configuration"][key] = value.clone();
        }
        r["configuration"]["board"] = json!(["As", "7d", "2c"]);
        r["configuration"]["max_nodes"] = json!(2_000_000);
        r["configuration"]["memory_budget_mb"] = json!(100_000);
    });
    assert!(estimate_of(&request)["decision_nodes"].as_u64().unwrap() > 100);
    assert!(engine_cli::preset("huge", "srp", "100").is_err());
    assert!(engine_cli::preset("small", "4bet", "20").is_err());
}

#[test]
fn the_published_example_is_accepted() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contract")
        .join("examples")
        .join("solve.postflop.dry_run.request.json");
    let text = std::fs::read_to_string(path).unwrap();
    let estimate = estimate_of(&serde_json::from_str(&text).unwrap());
    assert!(estimate["memory_bytes"].as_u64().unwrap() > 0);
}
