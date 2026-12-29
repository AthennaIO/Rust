//! Templates rendered with `.safe()`, against `View.renderSafe()` of `@athenna/view` 5.5.1.

#![allow(missing_docs)]

use athenna_view::SafeTemplateReason;
use athenna_view::prelude::*;
use serde_json::{Value as Json, json};

/// What `@athenna/view` 5.5.1 gave for each template: the error of `validateSafe()`, and
/// the output or the error of `renderSafe()`. A case without `data` uses `base`, and `big`
/// is `[key, text, times]`: a text repeated in the data, to keep the file small.
const ORACLE: &str = include_str!("oracle-safe.json");

/// The templates that render here as JavaScript does, and not as Node.js, with what they
/// give here: `= output`, or the reason of the error and its subject.
const DIFFERENT: &[(&str, &str)] = &[
    // Node.js reads only the first argument of these methods, where JavaScript reads the
    // others too, as a render without `.safe()` does.
    (r#"{{ csv.split(",", 1) }}"#, "= a"),
    (r#"{{ name.indexOf("a", 3) }}"#, "= -1"),
    (r#"{{ name.includes("A", 1) }}"#, "= false"),
    ("{{ list.includes(1, 1) }}", "= false"),
    (r#"{{ name.startsWith("n", 1) }}"#, "= true"),
    (r#"{{ name.endsWith("n", 2) }}"#, "= true"),
    ("{{ list.indexOf(1, 1) }}", "= -1"),
    // Node.js joins with the text `undefined`, where JavaScript joins with commas.
    ("{{ list.join(undefined) }}", "= 1,2,3"),
    // A hole in a list is `undefined` here, which the list accepts.
    ("{{ [1, , 2] }}", "= 1,,2"),
    // Refused in both, for another reason: these are expressions here, which the list does
    // not have, and texts that are not expressions in Node.js.
    ("{{ { a: 1 } }}", "forbidden ObjectExpression"),
    ("{{ await name }}", "forbidden AwaitExpression"),
    // Refused in both, for another reason: the reader of expressions here does not read
    // them, and Node.js reads them and refuses them.
    ("{{ list.some(x => { return x }) }}", "syntax"),
    ("{{ name instanceof Object }}", "syntax"),
    ("{{ new Date() }}", "syntax"),
    ("{{ this }}", "syntax"),
    ("{{ /x/.test(name) }}", "syntax"),
    ("{{ 1n }}", "syntax"),
    ("{{ name++ }}", "syntax"),
    // Node.js refuses the arrow function when the value is a text; here the text has no
    // `some()`.
    ("{{ name.some(x => x) }}", "value some()"),
    // Node.js gives the line of the `@if` for an error in the test of its `@elseif`.
    (
        "@if(zero)\nok\n@elseif(missing.name)\nno\n@end",
        "value name",
    ),
];

/// What a render gave, as written in [`DIFFERENT`].
fn result_of(render: &Json) -> String {
    match (&render["out"], &render["error"]) {
        (Json::String(output), _) => format!("= {output}"),
        (_, error) => match (&error["reason"], &error["subject"]) {
            (Json::String(reason), Json::String(subject)) => format!("{reason} {subject}"),
            (reason, _) => reason.as_str().unwrap_or_default().to_string(),
        },
    }
}

/// The data of a case.
fn data_of(oracle: &Json, case: &Json) -> Json {
    let mut data = match case.get("data") {
        Some(data) => data.clone(),
        None => oracle["base"].clone(),
    };

    if let (Some(Json::Array(big)), Json::Object(entries)) = (case.get("big"), &mut data) {
        let (key, text, times) = (&big[0], &big[1], &big[2]);
        let text = text.as_str().unwrap_or_default();
        let times = times.as_u64().unwrap_or_default() as usize;

        entries.insert(
            key.as_str().unwrap_or_default().into(),
            json!(text.repeat(times)),
        );
    }

    data
}

/// An error as the oracle writes it.
fn error_json(error: &ViewError) -> Json {
    match error {
        ViewError::SafeTemplate {
            reason,
            message,
            line,
            subject,
        } => json!({
            "reason": reason.to_string(),
            "line": line,
            "subject": subject,
            "message": message,
        }),
        other => json!({ "other": other.to_string() }),
    }
}

/// The same error: a mistake of syntax has the words of the reader of each version, at the
/// same line.
fn same_error(node: &Json, ours: &Json) -> bool {
    node == ours
        || (node["reason"] == "syntax"
            && ours["reason"] == "syntax"
            && node["line"] == ours["line"])
}

/// What a result is, for a message.
fn short(value: &Json) -> String {
    let text = value.to_string();

    match text.chars().count() > 120 {
        true => format!("{}…", text.chars().take(120).collect::<String>()),
        false => text,
    }
}

#[test]
fn renders_as_node() {
    let Ok(oracle) = serde_json::from_str::<Json>(ORACLE) else {
        unreachable!("the oracle is JSON")
    };
    let Some(cases) = oracle["cases"].as_array() else {
        unreachable!("the oracle has cases")
    };
    let mut failures = Vec::new();
    let mut different = Vec::new();

    for case in cases {
        let template = case["template"].as_str().unwrap_or_default();
        let compile = match View::validate_safe(template) {
            Ok(()) => Json::Null,
            Err(error) => error_json(&error),
        };
        let render = match View::render_raw(template, data_of(&oracle, case))
            .safe()
            .sync()
        {
            Ok(output) => json!({ "out": output }),
            Err(error) => json!({ "error": error_json(&error) }),
        };
        let same = same_error(&case["compile"], &compile)
            && match (&case["render"]["error"], &render["error"]) {
                (Json::Null, Json::Null) => case["render"] == render,
                (node, ours) => same_error(node, ours),
            };

        if let Some((_, expected)) = DIFFERENT
            .iter()
            .find(|(different, _)| *different == template)
        {
            if same {
                failures.push(format!("{template:?}: renders as Node.js now"));
            }

            if result_of(&render) != *expected {
                failures.push(format!("{template:?}: gives {}", short(&render)));
            }

            different.push(template);
        } else if !same {
            failures.push(format!(
                "{template:?}\n  node: {} / {}\n  ours: {} / {}",
                short(&case["compile"]),
                short(&case["render"]),
                short(&compile),
                short(&render),
            ));
        }
    }

    assert_eq!(
        different.len(),
        DIFFERENT.len(),
        "a template of DIFFERENT is not in the oracle"
    );
    assert!(
        failures.is_empty(),
        "{} of {}:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn refuses_a_template_too_long() {
    let error = View::validate_safe(&"x".repeat(100_001));

    assert!(matches!(
        error,
        Err(ViewError::SafeTemplate {
            reason: SafeTemplateReason::Limit,
            line: 1,
            ..
        })
    ));
    assert!(View::validate_safe(&"x".repeat(100_000)).is_ok());
    // Counted as JavaScript does: a character outside of the first plane is two.
    assert!(View::validate_safe(&"😀".repeat(50_001)).is_err());
}

#[test]
fn reads_only_its_data() {
    View::add_property("secret", "a property").ok();
    View::add_function("shout", |text: String| text.to_uppercase());
    View::add_tag("hello", Hello);

    let render = |template: &str| {
        View::render_raw(template, json!({ "name": "Ana" }))
            .safe()
            .sync()
    };

    assert_eq!(
        render("{{ secret }}|{{ name }}").as_deref(),
        Ok("undefined|Ana")
    );
    assert_eq!(
        render("{{ truncate }}|{{ Math }}").as_deref(),
        Ok("undefined|undefined")
    );
    assert!(matches!(
        render("{{ shout(name) }}"),
        Err(ViewError::SafeTemplate {
            reason: SafeTemplateReason::Forbidden,
            ..
        })
    ));
    // A tag of the application is refused by its name, even without `(`.
    assert!(matches!(
        render("@hello"),
        Err(ViewError::SafeTemplate {
            reason: SafeTemplateReason::Forbidden,
            ..
        })
    ));
    // Without `.safe()`, the same template reads all of them.
    assert_eq!(
        View::render_raw(
            "{{ secret }}|{{ shout(name) }}\n@hello()",
            json!({ "name": "Ana" })
        )
        .sync()
        .as_deref(),
        Ok("a property|ANAHello")
    );
}

struct Hello;

impl Tag for Hello {
    fn render(&self, tag: &mut TagCall) -> athenna_common::Result<()> {
        tag.write("Hello");

        Ok(())
    }
}

#[test]
fn renders_templates_of_names_and_paths_as_not_trusted() {
    View::create_template("safe.greeting", "Hello, {{ name.toUpperCase() }}");
    View::create_template("safe.include", "@include('safe.greeting')");

    let data =
        json!({ "name": "Ana", "package": "view", "author": "Ana", "email": "ana@example.com" });

    assert_eq!(
        View::render("safe.greeting", data.clone())
            .safe()
            .sync()
            .as_deref(),
        Ok("Hello, ANA")
    );
    assert!(matches!(
        View::render("safe.include", data.clone()).safe().sync(),
        Err(ViewError::SafeTemplate { subject: Some(subject), .. }) if subject == "@include"
    ));
    assert!(matches!(
        View::render("safe.missing", data.clone()).safe().sync(),
        Err(ViewError::NotFound { .. })
    ));

    let copyright = View::render_raw_by_path("tests/views/components/copyright.edge", data.clone())
        .safe()
        .sync();

    assert!(copyright.is_ok_and(|text| text.contains("(c) Ana <ana@example.com>")));
}

#[tokio::test]
async fn renders_with_await_without_waiting() {
    View::add_function("later", async || "later");
    View::add_tag("slow", Slow);

    let html = View::render_raw("{{ name }}", json!({ "name": "Ana" }))
        .safe()
        .await;

    assert_eq!(html.as_deref(), Ok("Ana"));
    assert!(
        View::render_raw("{{ await later() }}", ())
            .safe()
            .await
            .is_err()
    );
    assert!(
        View::render_raw("@slow()\nx\n@end", ())
            .safe()
            .await
            .is_err()
    );
}

struct Slow;

impl AsyncTag for Slow {
    fn block(&self) -> bool {
        true
    }

    async fn render(&self, tag: &mut TagCall) -> athenna_common::Result<()> {
        let children = tag.children()?;

        tag.write_raw(&children);

        Ok(())
    }
}

#[test]
fn counts_what_it_writes_as_javascript() {
    let render = |text: String| {
        View::render_raw("{{ text }}", json!({ "text": text }))
            .safe()
            .sync()
    };

    // 60.000 characters, 120.000 bytes.
    assert!(render("é".repeat(60_000)).is_ok_and(|html| html.chars().count() == 60_000));
    // 50.000 characters out of the first plane are 100.000 units of UTF-16.
    assert!(render("😀".repeat(50_000)).is_ok());
    assert!(matches!(
        render("😀".repeat(50_001)),
        Err(ViewError::SafeTemplate { reason: SafeTemplateReason::Limit, message, .. })
            if message == "The template writes more than 100000 characters"
    ));
}

/// The most a render that reaches the limit of steps may take: a million steps take about 200
/// milliseconds, and some seconds in a build for debugging.
const FULL_RUN: std::time::Duration =
    std::time::Duration::from_secs(if cfg!(debug_assertions) { 10 } else { 2 });

/// Whether a render stopped at the limit of steps.
fn does_too_much(html: &Result<String, ViewError>) -> bool {
    matches!(
        html,
        Err(ViewError::SafeTemplate { reason: SafeTemplateReason::Limit, message, .. })
            if message == "The template does too much"
    )
}

#[test]
fn stops_soon_what_does_too_much() {
    let doubled = (1..=30)
        .map(|level| format!("@each(v{level} in [[v{}, v{}]])\n", level - 1, level - 1))
        .collect::<String>();
    let ends = "@end\n".repeat(30);
    let text = json!({ "text": "x".repeat(100_000) });
    let cases = [
        // A list that holds the same list 2^30 times.
        (
            format!("{doubled}{{{{ v30 }}}}\n{ends}"),
            json!({ "v0": "x" }),
        ),
        (
            format!("{doubled}{{{{ v30 == 'x' }}}}\n{ends}"),
            json!({ "v0": "x" }),
        ),
        // A long text read again for each of its characters.
        (
            "@each(c in text)\n{{ text.includes('y') }}\n@end".into(),
            text.clone(),
        ),
        (
            "@each(c in text)\n{{ (text + text + text).length }}\n@end".into(),
            text.clone(),
        ),
        (
            "@each(c in text)\n{{ text.split('').length }}\n@end".into(),
            text.clone(),
        ),
        ("@each(c in text)\n{{ text == text }}\n@end".into(), text),
    ];

    for (template, data) in cases {
        let start = std::time::Instant::now();
        let html = View::render_raw(&template, data).safe().sync();

        assert!(does_too_much(&html), "{template:.60}: {html:?}");
        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{template:.60}"
        );
    }
}

#[test]
fn counts_the_work_of_everything_in_the_list() {
    // `b` has 800.000 characters, `n` as many and differs at the end, `e` has 400.000 out of
    // ASCII, `t` has 800.000 and only the last out of ASCII, `l` has ten `b`, and each expression runs 50.000 times. Each round writes a line
    // break: 50.000 of them stay within the limit of what a render writes.
    let template = |expression: &str| {
        [
            "@each(l in [[b, b, b, b, b, b, b, b, b, b]])",
            "@each(c in rounds)",
            &format!("@if({expression})"),
            "@end",
            "@end",
            "@end",
        ]
        .join("\n")
    };
    let data = json!({
        "b": "1".repeat(800_000),
        "n": format!("{}y", "1".repeat(799_999)),
        "e": "é".repeat(400_000),
        "t": format!("{}é", "1".repeat(799_999)),
        "rounds": "x".repeat(50_000),
    });
    // The length of a text is counted once, a character of ASCII is found at once, and one out
    // of ASCII from the start of the text.
    let cheap = [
        "b.length",
        "b[0]",
        "b[799999]",
        "e.length",
        "e[1]",
        "t[0]",
        "!b",
        "b && n",
        "b || n",
        "b ?? n",
        "b ? n : b",
        "l",
        "l.length",
        "l[0]",
        "[b, n]",
        "l.slice(1)",
    ];
    let costly = [
        "e[399999]",
        "t[799999]",
        "-b",
        "+b",
        "b * 1",
        "b - 1",
        "b / 2",
        "b % 2",
        "b == n",
        "b === n",
        "b != n",
        "b !== n",
        "b < n",
        "b <= n",
        "b > n",
        "b >= n",
        "b + ''",
        "'' + b",
        "`${b}`",
        "String(b)",
        "b.toUpperCase()",
        "b.toLowerCase()",
        "b.trim()",
        "b.includes('y')",
        "b.startsWith(n)",
        "b.endsWith(n)",
        "b.indexOf('y')",
        "b.slice(1)",
        "b.split('y')",
        "b.split('')",
        "b.split()",
        "l.join()",
        "l.join(b)",
        "[1, 2, 3].join(b)",
        "l.includes(n)",
        "l.indexOf(n)",
        "l.some(x => x == n)",
        "l.every(x => x == b)",
        "String(l)",
        "`${l}`",
        "l == n",
        "l + ''",
        "-l",
    ];

    for expression in cheap.iter().chain(&costly) {
        let start = std::time::Instant::now();
        let html = View::render_raw(&template(expression), data.clone())
            .safe()
            .sync();

        match cheap.contains(expression) {
            true => assert!(html.is_ok(), "{expression}: {html:?}"),
            false => assert!(does_too_much(&html), "{expression}: {html:?}"),
        }

        assert!(
            start.elapsed() < std::time::Duration::from_secs(2),
            "{expression}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn counts_the_items_a_method_goes_through() {
    // `l` has 100.000 items, and each expression runs 50.000 times.
    let template = |expression: &str| format!("@each(c in rounds)\n@if({expression})\n@end\n@end");
    let data = json!({ "l": vec![1; 100_000], "rounds": "x".repeat(50_000) });
    let cheap = [
        "l",
        "!l",
        "l.length",
        "l[0]",
        "l[99999]",
        "[l, l]",
        "[l, l].length",
        // They stop at the first item that answers.
        "l.some(x => x)",
        "l.every(x => !x)",
    ];
    // As `slice()`, every other method of a list goes through it.
    let costly = [
        "l.slice(1)",
        "l.slice(1).length",
        "l.slice(-99999)",
        "l.slice(0, 1)",
        "l.join('')",
        "l.join()",
        "l.includes('y')",
        "l.indexOf('y')",
        "l.some(x => !x)",
        "l.every(x => x)",
        "String(l)",
        "`${l}`",
        "l + ''",
        "l == 'x'",
        "-l",
    ];

    for expression in cheap.iter().chain(&costly) {
        let start = std::time::Instant::now();
        let html = View::render_raw(&template(expression), data.clone())
            .safe()
            .sync();

        match cheap.contains(expression) {
            true => assert!(html.is_ok(), "{expression}: {html:?}"),
            false => assert!(does_too_much(&html), "{expression}: {html:?}"),
        }

        assert!(
            start.elapsed() < FULL_RUN,
            "{expression}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn holds_no_copies_of_a_list() {
    // `l` has 100 000 items. A copy of it is counted by its items, and walking over it makes
    // none.
    let slices = vec!["l.slice(0)"; 140].join(", ");
    let levels = 60;
    let nested = (1..=levels)
        .map(|level| format!("@each(v{level} in l)\n"))
        .collect::<String>();
    let tests = (1..=20).fold("x == 'y'".to_string(), |body, level| {
        format!("l.some(v{level} => {body})")
    });
    let cases = [
        format!("@if([{slices}].length)\nx\n@end"),
        format!("{nested}{}", "@end\n".repeat(levels)),
        format!("{{{{ {tests} }}}}"),
    ];

    for template in cases {
        let start = std::time::Instant::now();
        let html = View::render_raw(&template, json!({ "l": vec!["x"; 100_000] }))
            .safe()
            .sync();

        assert!(does_too_much(&html), "{template:.60}: {html:?}");
        assert!(start.elapsed() < FULL_RUN, "{template:.60}");
    }
}

#[test]
fn counts_the_keys_of_an_object_before_walking_over_it() {
    // Each `@each` puts the 100.000 keys in order: the render stops at about the tenth.
    let object = (0..100_000)
        .map(|index| (format!("k{index}"), json!(index)))
        .collect::<serde_json::Map<_, _>>();
    let template = (1..=30)
        .map(|level| format!("@each(v{level} in o)\n"))
        .collect::<String>()
        + &"@end\n".repeat(30);
    let start = std::time::Instant::now();
    let html = View::render_raw(&template, json!({ "o": object }))
        .safe()
        .sync();

    assert!(does_too_much(&html), "{html:?}");
    assert!(
        matches!(html, Err(ViewError::SafeTemplate { line, .. }) if line <= 11),
        "{html:?}"
    );
    assert!(start.elapsed() < FULL_RUN);
}

#[test]
fn refuses_what_is_nested_too_deep_on_a_small_stack() {
    let thread = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let templates = [
                format!("{{{{ {}name{} }}}}", "(".repeat(20_000), ")".repeat(20_000)),
                format!("{{{{ {}name }}}}", "!".repeat(50_000)),
                format!("{{{{ {}1{} }}}}", "[".repeat(20_000), "]".repeat(20_000)),
                format!("{{{{ {}1 }}}}", "-".repeat(50_000)),
                format!("{{{{ {} }}}}", vec!["name ? 1 :"; 10_000].join(" ") + " 0"),
                format!("{{{{ {}1 }}}}", "`${".repeat(10_000) + &"}`".repeat(10_000)),
                format!(
                    "{}x\n{}",
                    "@if(name)\n".repeat(10_000),
                    "@end\n".repeat(10_000)
                ),
                format!(
                    "{}x\n{}",
                    "@each(c in name)\n".repeat(10_000),
                    "@end\n".repeat(10_000)
                ),
            ];

            for template in templates {
                assert!(View::validate_safe(&template).is_err(), "{template:.40}");
                assert!(
                    View::render_raw(&template, json!({ "name": "Ana" }))
                        .safe()
                        .sync()
                        .is_err(),
                    "{template:.40}"
                );
            }
        });

    assert!(thread.is_ok_and(|thread| thread.join().is_ok()));
}
