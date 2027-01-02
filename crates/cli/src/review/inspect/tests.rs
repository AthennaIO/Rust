#![cfg(unix)]

use serde_json::{Value, json};
use tempfile::TempDir;

use super::super::reviewer::Agent;
use super::super::tests::{fake, project, write};
use super::{inspect, name};

fn words(text: &[&str]) -> Vec<String> {
    text.iter().map(ToString::to_string).collect()
}

#[test]
fn takes_the_route_in_one_text_or_in_two() {
    assert_eq!(
        name(&words(&["get /orders/:id"])).unwrap(),
        "GET /orders/:id"
    );
    assert_eq!(name(&words(&["POST", "/orders"])).unwrap(), "POST /orders");
    assert_eq!(name(&words(&["/orders"])).unwrap(), "/orders");

    for wrong in [
        &[][..],
        &["orders"],
        &["READ", "/orders"],
        &["GET", "/a", "/b"],
    ] {
        assert!(name(&words(wrong)).is_err(), "{wrong:?}");
    }
}

/// An agent that answers the question by its schema, and keeps what the others received.
fn agent(folder: &TempDir, route: &Value) -> super::Reviewer {
    let answer = |value: &Value| json!({ "structured_output": value, "total_cost_usd": 0.5 });
    let finding = json!({ "findings": [{
        "file": "src/orders.rs", "line": 2, "code": "fn two() {}", "level": "important",
        "problem": "No owner.", "effect": "Ana sees the order of Lima.", "fix": "Filter it.",
    }] });
    let script = format!(
        "input=$(cat)\ncase \"$*\" in\n*found*) echo '{}' ;;\n*findings*) printf '%s' \"$input\" > \"{}\"; echo '{}' ;;\n*) echo '{}' ;;\nesac",
        answer(route),
        folder.path().join("prompt.txt").display(),
        answer(&finding),
        answer(&json!({ "answers": [{ "id": 0, "real": true, "important": true, "why": "" }] })),
    );

    fake(folder, Agent::Claude, &script)
}

fn step(line: usize, code: &str) -> Value {
    json!({ "file": "src/orders.rs", "line": line, "code": code, "what": "It runs." })
}

#[tokio::test]
async fn shows_the_steps_and_what_is_wrong_in_them() {
    let folder = project();
    let steps = json!([
        step(1, "fn one() {}"),
        step(9, "fn two() {}"),
        step(3, "fn no() {}")
    ]);
    let route = json!({ "found": true, "reason": "", "steps": steps });
    let reviewer = agent(&folder, &route);
    let name = "GET /orders/:id".to_string();
    let review = inspect(&reviewer, name, Some("data"), folder.path(), None)
        .await
        .unwrap();
    let text = review.text();

    assert!(text.contains("GET /orders/:id\n  1. src/orders.rs:1  It runs."));
    assert!(text.contains("  2. src/orders.rs:2  It runs."));
    assert!(text.contains("IMPORTANT  src/orders.rs:2"));
    assert!(text.contains("1 step(s) of the agent are not in the code"));
    assert!((review.dollars - 1.5).abs() < 0.01);

    let prompt = std::fs::read_to_string(folder.path().join("prompt.txt")).unwrap();

    assert!(prompt.contains("This time there is no change"));
    assert!(prompt.contains("+fn one() {}"));
    assert!(prompt.contains("Our rules."));
}

#[tokio::test]
async fn a_route_that_is_not_there_is_an_error() {
    let folder = project();

    for (route, message) in [
        (
            json!({ "found": false, "reason": "There is POST /orders.", "steps": [] }),
            "There is POST /orders.",
        ),
        (
            json!({ "found": true, "reason": "", "steps": [step(1, "fn invented() {}")] }),
            "no step",
        ),
    ] {
        let reviewer = agent(&folder, &route);
        let found = inspect(&reviewer, "/nothing".to_string(), None, folder.path(), None).await;

        assert!(found.unwrap_err().to_string().contains(message));
    }

    write(folder.path(), ".env", "KEY=secret\n");

    let env = json!({ "file": ".env", "line": 1, "code": "KEY=secret", "what": "The key." });
    let route = json!({ "found": true, "reason": "", "steps": [step(1, "fn one() {}"), env] });
    let reviewer = agent(&folder, &route);

    inspect(
        &reviewer,
        "/orders".to_string(),
        Some("data"),
        folder.path(),
        None,
    )
    .await
    .unwrap();

    let prompt = std::fs::read_to_string(folder.path().join("prompt.txt")).unwrap();

    assert!(!prompt.contains("KEY=secret"));
}
