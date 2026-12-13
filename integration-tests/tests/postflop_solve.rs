//! Postflop solving end to end through the request text: results, node paths, convergence,
//! batches, errors, determinism and a golden value.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::{json, Value};

fn betting() -> Value {
    json!({"sizes": [[{"pot_fraction": 1.0}]], "max_aggressions": 1,
           "always_all_in": false, "all_in_stack_fraction": null})
}

fn street() -> Value {
    json!({"oop": betting(), "ip": betting(), "allow_donk": true,
           "merge_tolerance": null, "all_in_below_spr": null})
}

/// The half-bluffing river: IP has six aces and six jack-tens against queens.
fn river() -> Value {
    json!({
        "schema_version": "1.0",
        "operation": "solve",
        "game": {"variant": "NLHE", "format": "cash", "players": 2, "pot": 10,
                 "effective_stack": 100, "rake": {"percent": 0, "cap": null}},
        "configuration": {
            "street": "river",
            "board": ["2c", "3d", "7h", "8s", "Kc"],
            "oop_position": "BB", "ip_position": "BTN", "previous_aggressor": null,
            "streets": [street()],
            "ranges": {"oop": {"QQ": 1}, "ip": {"AA": 1, "JTo": 0.5}},
            "max_nodes": 1000, "memory_budget_mb": 100,
            "iterations": 1000, "seed": 1,
            "target_exploitability_percent_pot": 0.5
        }
    })
}

fn with(mutate: impl FnOnce(&mut Value)) -> Value {
    let mut request = river();
    mutate(&mut request);
    request
}

fn run(request: &Value) -> (Vec<Value>, i32) {
    let (messages, code) = engine_cli::handle(&request.to_string());
    let lines = messages
        .iter()
        .map(|m| serde_json::from_str(&m.to_line().unwrap()).unwrap())
        .collect();
    (lines, code)
}

fn solve(request: &Value) -> Vec<Value> {
    let (lines, code) = run(request);
    assert_eq!(code, 0, "{lines:?}");
    lines
}

fn result(lines: &[Value]) -> &Value {
    let last = lines.last().unwrap();
    assert_eq!(last["type"], "result");
    last
}

fn error_of(request: &Value) -> (String, String) {
    let (lines, code) = run(request);
    assert_ne!(code, 0, "{lines:?}");
    let error = &lines.last().unwrap()["error"];
    (
        error["code"].as_str().unwrap().to_owned(),
        error["message"].as_str().unwrap().to_owned(),
    )
}

fn node<'a>(result: &'a Value, path: &Value) -> &'a Value {
    result["strategies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["path"] == *path)
        .unwrap()
}

/// Mean frequency of the action over the hands starting with `rank`.
fn frequency(node: &Value, rank: char, action: &str) -> f64 {
    let a = node["actions"]
        .as_array()
        .unwrap()
        .iter()
        .position(|x| x == action)
        .unwrap();
    let picked: Vec<f64> = node["frequencies"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(hand, _)| hand.starts_with(rank))
        .map(|(_, p)| p[a].as_f64().unwrap())
        .collect();
    picked.iter().sum::<f64>() / picked.len() as f64
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

#[test]
fn a_river_solve_reports_the_known_solution() {
    let lines = solve(&river());
    assert_eq!(lines[0]["type"], "accepted");
    let progress = &lines[1];
    assert_eq!(progress["type"], "progress");
    assert!(number(&progress["progress"]["exploitability_percent_pot"]) >= 0.0);
    assert!(number(&progress["progress"]["exploitability_bb"]) >= 0.0);

    let r = result(&lines);
    assert_eq!(r["status"], "completed");
    let meta = &r["metadata"];
    assert_eq!(meta["algorithm"], "dcfr");
    assert_eq!(meta["convergence"]["status"], "converged");
    assert!(number(&meta["convergence"]["exploitability_percent_pot"]) <= 0.5);
    // Stopped early, at the first measurement that met the target.
    assert!(number(&meta["iterations"]) < 1000.0);
    assert!((number(&meta["values_bb"][1]) - 7.5).abs() < 0.1);
    assert_eq!(meta["coverage"]["boards"], json!([1]));

    // Without `nodes`, every decision of the street.
    assert_eq!(r["strategies"].as_array().unwrap().len(), 4);
    let facing = node(r, &json!(["check", "bet:10"]));
    assert_eq!(facing["player"], "BB");
    assert!((frequency(facing, 'Q', "call") - 0.5).abs() < 0.05);
    let bettor = node(r, &json!(["check"]));
    assert!((frequency(bettor, 'J', "bet:10") - 0.5).abs() < 0.05);
    for entry in r["strategies"].as_array().unwrap() {
        for probabilities in entry["frequencies"].as_object().unwrap().values() {
            let sum: f64 = probabilities.as_array().unwrap().iter().map(number).sum();
            assert!((sum - 1.0).abs() < 1e-6);
        }
        assert!(entry.get("ev_bb").is_none());
    }
}

#[test]
fn nodes_behind_a_card_are_asked_for_by_path() {
    let request = with(|r| {
        let c = &mut r["configuration"];
        c["street"] = json!("turn");
        c["board"] = json!(["2c", "3d", "7h", "8s"]);
        c["streets"] = json!([street(), street()]);
        c["iterations"] = json!(20);
        c["nodes"] = json!([{"path": ["check", "check", "deal:Kc", "check"], "ev": true}]);
    });
    let lines = solve(&request);
    let r = result(&lines);
    let entry = &r["strategies"][0];
    assert_eq!(r["strategies"].as_array().unwrap().len(), 1);
    assert_eq!(entry["board"], json!(["2c", "3d", "7h", "8s", "Kc"]));
    assert_eq!(entry["player"], "BTN");
    assert_eq!(
        entry["ev_bb"].as_object().unwrap().len(),
        entry["frequencies"].as_object().unwrap().len()
    );
    assert_eq!(r["metadata"]["coverage"]["boards"][0], 1);
}

#[test]
fn no_target_means_unknown_and_a_missed_one_not_converged() {
    let unknown = with(|r| {
        r["configuration"]
            .as_object_mut()
            .unwrap()
            .remove("target_exploitability_percent_pot");
        r["configuration"]["iterations"] = json!(5);
    });
    let lines = solve(&unknown);
    assert_eq!(
        result(&lines)["metadata"]["convergence"]["status"],
        "unknown"
    );
    let missed = with(|r| {
        r["configuration"]["iterations"] = json!(1);
        r["configuration"]["target_exploitability_percent_pot"] = json!(0.0001);
    });
    let lines = solve(&missed);
    assert_eq!(
        result(&lines)["metadata"]["convergence"]["status"],
        "not_converged"
    );
}

#[test]
fn bad_requests_are_refused_before_solving() {
    let code = |mutate: fn(&mut Value)| error_of(&with(mutate)).0;
    assert_eq!(
        code(|r| {
            r["configuration"]
                .as_object_mut()
                .unwrap()
                .remove("iterations");
        }),
        "INVALID_REQUEST"
    );
    assert_eq!(
        code(|r| r["configuration"]["algorithm"] = json!("magic")),
        "INVALID_REQUEST"
    );
    assert_eq!(
        code(|r| r["configuration"]["memory_budget_mb"] = json!(0)),
        "INSUFFICIENT_MEMORY"
    );
    assert_eq!(
        code(|r| r["configuration"]["nodes"] = json!([{"path": ["call"]}])),
        "INVALID_REQUEST"
    );
}

#[test]
fn a_board_set_solves_each_board_and_survives_a_bad_one() {
    let request = with(|r| {
        r["configuration"]["board"] = json!([]);
        r["configuration"]["iterations"] = json!(20);
        r["configuration"]["batch"] = json!({"boards": {"list": [
            ["2c", "3d", "7h", "8s", "Kc"],
            ["2c", "2c", "7h", "8s", "Kc"],
            ["4c", "5d", "9h", "9s", "Ks"]
        ]}});
    });
    let lines = solve(&request);
    let results: Vec<&Value> = lines.iter().filter(|l| l["type"] == "result").collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["item"]["index"], 0);
    assert_eq!(results[1]["item"]["board"][4], "Ks");
    assert_ne!(results[0]["solution_id"], results[1]["solution_id"]);
    let errors: Vec<&Value> = lines.iter().filter(|l| l["type"] == "error").collect();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["item"]["index"], 1);
}

#[test]
fn drawn_boards_keep_their_texture_and_repeat_with_the_seed() {
    let request = with(|r| {
        r["configuration"]["board"] = json!([]);
        r["configuration"]["iterations"] = json!(2);
        r["configuration"]["batch"] =
            json!({"boards": {"count": 4, "seed": 9, "suits": "monotone"}});
    });
    let boards = |request: &Value| -> Vec<Value> {
        solve(request)
            .iter()
            .filter(|l| l["type"] == "result")
            .map(|l| l["item"]["board"].clone())
            .collect()
    };
    let first = boards(&request);
    assert_eq!(first.len(), 4);
    assert_eq!(first, boards(&request));
    for board in &first {
        let suit = |i: usize| board[i].as_str().unwrap().chars().nth(1).unwrap();
        assert!(suit(0) == suit(1) && suit(1) == suit(2), "{board}");
    }
}

#[test]
fn a_sweep_compares_one_parameter() {
    let request = with(|r| {
        r["configuration"]["batch"] = json!({"sweep": {"rake_percent": [0, 10]}});
    });
    let lines = solve(&request);
    let pots: Vec<f64> = lines
        .iter()
        .filter(|l| l["type"] == "result")
        .map(|l| number(&l["metadata"]["values_bb"][0]) + number(&l["metadata"]["values_bb"][1]))
        .collect();
    assert_eq!(pots.len(), 2);
    assert!(pots[0] > pots[1] + 0.3, "{pots:?}");

    let two = with(|r| {
        r["configuration"]["batch"] =
            json!({"sweep": {"rake_percent": [0], "effective_stack": [10]}});
    });
    assert_eq!(error_of(&two).0, "INVALID_REQUEST");
    let all_fail = with(|r| {
        r["configuration"]["batch"] = json!({"sweep": {"effective_stack": [-1]}});
    });
    assert!(error_of(&all_fail).1.contains("every item"));
}

/// Same request, same version: the same messages, apart from the wall time.
#[test]
fn the_same_request_gives_the_same_output() {
    let strip = |mut lines: Vec<Value>| {
        for line in &mut lines {
            if let Some(meta) = line.get_mut("metadata").and_then(Value::as_object_mut) {
                meta.remove("computation_time_ms");
            }
        }
        lines
    };
    assert_eq!(strip(solve(&river())), strip(solve(&river())));
}

/// Values recorded from algorithm version 2. A change here means the solver's numbers changed:
/// bump the version and record why. The tolerance only absorbs differences between platforms.
#[test]
fn golden_values_of_a_small_turn_spot() {
    let request = with(|r| {
        let c = &mut r["configuration"];
        c["street"] = json!("turn");
        c["board"] = json!(["Ks", "9d", "4c", "7s"]);
        c["streets"] = json!([street(), street()]);
        c["ranges"] =
            json!({"oop": {"AK": 1, "QQ": 1, "76s": 1}, "ip": {"AQ": 1, "JJ": 1, "T8s": 1}});
        c["iterations"] = json!(50);
        c.as_object_mut()
            .unwrap()
            .remove("target_exploitability_percent_pot");
    });
    let lines = solve(&request);
    let meta = &result(&lines)["metadata"];
    let got = [
        number(&meta["values_bb"][0]),
        number(&meta["values_bb"][1]),
        number(&meta["convergence"]["exploitability_bb"]),
    ];
    let golden = [9.972_080_681_820, 0.027_919_318_180, 0.009_978_897_623];
    for (g, expected) in got.iter().zip(golden) {
        assert!((g - expected).abs() < 1e-6, "{got:?}");
    }
}

#[test]
fn the_contract_example_solves_and_converges() {
    let text = include_str!("../../contract/examples/solve.postflop.request.json");
    let lines = solve(&serde_json::from_str(text).unwrap());
    let r = result(&lines);
    assert_eq!(r["metadata"]["convergence"]["status"], "converged");
    assert_eq!(r["strategies"].as_array().unwrap().len(), 3);
}

#[test]
fn abstraction_and_precision_are_declared() {
    let request = with(|r| {
        let c = &mut r["configuration"];
        c["iterations"] = json!(20);
        c["precision"] = json!("compact");
        c["card_buckets"] = json!({"river": 2});
        c["streets"][0]["merge_tolerance"] = json!(0.1);
        c["threads"] = json!(2);
    });
    let lines = solve(&request);
    let r = result(&lines);
    let coverage = &r["metadata"]["coverage"];
    assert_eq!(coverage["precision"], "compact");
    assert_eq!(coverage["card_buckets"], json!([null, null, 2]));
    let warnings = r["warnings"].to_string();
    assert!(warnings.contains("Card abstraction"), "{warnings}");
    assert!(warnings.contains("Bet size abstraction"), "{warnings}");

    let code = |mutate: fn(&mut Value)| error_of(&with(mutate)).0;
    for bad in [
        code(|r| r["configuration"]["precision"] = json!("half")),
        code(|r| r["configuration"]["card_buckets"] = json!({"river": 0})),
        code(|r| r["configuration"]["threads"] = json!(0)),
    ] {
        assert_eq!(bad, "INVALID_REQUEST");
    }
}

#[test]
fn threads_do_not_change_the_messages() {
    let run_with = |threads: u64| {
        let mut lines = solve(&with(|r| {
            let c = &mut r["configuration"];
            c["street"] = json!("turn");
            c["board"] = json!(["2c", "3d", "7h", "8s"]);
            c["streets"] = json!([street(), street()]);
            c["iterations"] = json!(20);
            c["threads"] = json!(threads);
        }));
        for line in &mut lines {
            // Ids are derived from the request text, which names the thread count.
            for key in ["job_id", "solution_id"] {
                line.as_object_mut().unwrap().remove(key);
            }
            if let Some(meta) = line.get_mut("metadata").and_then(Value::as_object_mut) {
                meta.remove("computation_time_ms");
            }
        }
        lines
    };
    assert_eq!(run_with(1), run_with(4));
}
