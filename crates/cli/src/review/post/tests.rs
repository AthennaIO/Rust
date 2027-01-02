use std::collections::HashSet;

use serde_json::{Value, json};

use super::super::change::{Change, shown_lines};
use super::super::finding::Finding;
use super::super::tests::{project, write};
use super::{Draft, Held, Texts, body, check, drafts, shown};

fn finding(line: usize, level: &str, subject: &str) -> Finding {
    serde_json::from_value(json!({
        "file": "src/orders.rs", "line": line, "code": "", "level": level, "subject": subject,
        "problem": "", "effect": "", "fix": "",
    }))
    .unwrap()
}

fn text(id: usize, text: &str, more: &Value) -> Value {
    let mut value = json!({
        "id": id, "text": text, "already_said": false, "is_security": false, "has_secret": false,
    });

    for (name, flag) in more.as_object().unwrap() {
        value[name] = flag.clone();
    }

    value
}

fn texts(comments: &Value) -> Texts {
    serde_json::from_value(json!({
        "opening": "I read the change and left some ideas.",
        "note": "Written with the help of an AI, with athenna ai:review.",
        "comments": comments,
    }))
    .unwrap()
}

#[test]
fn what_was_said_and_what_is_secret_never_go() {
    let folder = project();
    let key = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");

    write(
        folder.path(),
        "src/orders.rs",
        &format!("fn one() {{}}\nconst KEY: &str = \"{key}\";\n"),
    );

    let change = Change::read(folder.path(), None).unwrap();
    let findings = [
        finding(1, "important", "data"),
        finding(2, "important", "security"),
        finding(1, "small", "quality"),
        finding(1, "small", "data"),
        finding(1, "small", "data"),
        finding(1, "small", "data"),
    ];
    let texts = texts(&json!([
        text(0, "Could we lock this row?", &json!({})),
        text(1, "There is a key here.", &json!({})),
        text(2, "Said before.", &json!({ "already_said": true })),
        text(3, "A password is here.", &json!({ "has_secret": true })),
        text(4, &format!("Take {key} out."), &json!({})),
    ]));
    let (drafts, held) = drafts(&findings, &texts, &change, false);

    assert_eq!(drafts.len(), 1);
    assert_eq!(
        held,
        Held {
            said: 1,
            secrets: 3,
            without_text: 1
        }
    );
    assert!(shown(&drafts, &held).contains("src/orders.rs:1\n  Could we lock this row?"));
    assert!(!shown(&drafts, &held).contains(&key));
}

/// The person may still choose it, because a small project sometimes has no other way.
#[test]
fn security_in_a_public_repository_is_not_chosen_by_itself() {
    let folder = project();
    let change = Change::read(folder.path(), None).unwrap();
    let findings = [
        finding(1, "important", "security"),
        finding(1, "important", "data"),
        finding(1, "important", "data"),
        finding(1, "small", "data"),
    ];
    let texts = texts(&json!([
        text(0, "One.", &json!({})),
        text(1, "Two.", &json!({ "is_security": true })),
        text(2, "Three.", &json!({})),
        text(3, "Four.", &json!({})),
    ]));
    let chosen = |is_public| {
        let (drafts, _) = drafts(&findings, &texts, &change, is_public);

        drafts
            .iter()
            .map(|draft| draft.is_chosen)
            .collect::<Vec<_>>()
    };

    assert_eq!(chosen(true), [false, false, true, false]);
    assert_eq!(chosen(false), [true, true, true, false]);
}

#[test]
fn a_line_that_the_pull_request_does_not_show_goes_in_the_text() {
    let patch = "@@ -1,2 +8,3 @@ fn one()\n same\n-old\n+new\n+other\n@@ -9 +20 @@\n+last";

    assert_eq!(shown_lines(patch), [8, 9, 10, 20]);

    let draft = |line| Draft {
        file: "src/orders.rs".to_string(),
        line,
        text: format!("About {line}."),
        is_chosen: true,
        is_exposed: false,
    };
    let lines: HashSet<_> = shown_lines(patch)
        .into_iter()
        .map(|line| ("src/orders.rs".to_string(), line))
        .collect();
    let (inside, outside) = (draft(9), draft(40));
    let review = body(&texts(&json!([])), &[&inside, &outside], &lines, "abc");

    assert_eq!(review["event"], "COMMENT");
    assert_eq!(review["commit_id"], "abc");
    assert_eq!(
        review["comments"],
        json!([{ "path": "src/orders.rs", "line": 9, "side": "RIGHT", "body": "About 9." }])
    );

    let text = review["body"].as_str().unwrap();

    assert!(text.starts_with("I read the change"));
    assert!(text.contains("`src/orders.rs:40`: About 40."));
    assert!(text.contains("help of an AI"));
}

#[test]
fn does_not_start_without_a_pull_request() {
    let folder = project();
    let error = check(folder.path(), &Err("there is none".to_string())).unwrap_err();

    assert!(error.to_string().contains("there is none"));
}
