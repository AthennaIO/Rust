//! The globals of Edge, as `truncate()` and `html.escape()`, against Edge 6.5.1.

#![allow(missing_docs)]

use athenna_view::prelude::*;
use serde_json::Value as Json;

/// What Edge 6.5.1 wrote for each template, from `globals.mjs` and `globals2.mjs`.
const ORACLE: &str = include_str!("oracle-globals.json");

/// The templates, with their data, that render otherwise than in Edge, on purpose.
const DIFFERENT: &[(&str, &str)] = &[
    // Edge gives a value by accident of JavaScript for some values that are not a text or a
    // list, and fails for the others. Here they all fail.
    ("{{ titleCase(value) }}", r#"{"value":1.5}"#),
    ("{{ titleCase(value) }}", r#"{"value":[]}"#),
    ("{{ sentence(value) }}", "{\"value\":\"\u{2028}\"}"),
    // Edge writes the values of the attributes without escaping them.
    ("{{ html.attrs(value) }}", r#"{"value":"<b>x</b>"}"#),
    ("{{ html.attrs(value) }}", r#"{"value":"it's"}"#),
    ("{{ html.attrs(value) }}", r#"{"value":"</script>"}"#),
    (
        "{{ html.attrs(value) }}",
        r#"{"value":["<a>",{"b":"</script>"}]}"#,
    ),
    (
        "{{ html.attrs({ title: '<script>', style: 'a: b' }) }}",
        "{}",
    ),
    // Edge writes as they are the keys of objects, and the lines broken by `\u2028`.
    ("{{ inspect(value) }}", "{\"value\":\"\u{2028}\"}"),
    (r#"{{ inspect({ 'a\\"b': 1 }) }}"#, "{}"),
    // As above, and Edge names an arrow function after the key it was written at.
    (
        "{{ inspect({ '<b>': '<i>', f: inspect, g: x => x, n: -Infinity, u: undefined, z: -0, e: [[]], o: {} }) }}",
        "{}",
    ),
    // A safe text is its text, where Edge reads the keys of its object.
    ("{{ html.classNames(html.safe('a'), 'b') }}", "{}"),
    // Edge fails for an object whose `toString` is not a function.
    ("{{ html.classNames({ toString: 1 }) }}", "{}"),
];

#[test]
fn renders_the_globals_as_edge() {
    let Ok(Json::Array(cases)) = serde_json::from_str::<Json>(ORACLE) else {
        unreachable!("the oracle is a list")
    };
    let mut failures = Vec::new();
    let mut different = Vec::new();

    for case in &cases {
        let template = case["template"].as_str().unwrap_or_default();
        let data = case["data"].to_string();
        let ours = View::render_raw(template, case["data"].clone()).sync();
        let same = match (&case["output"], ours) {
            (Json::String(edge), Ok(ours)) => *edge == ours,
            (Json::Null, Err(_)) => true,
            _ => false,
        };

        match (same, DIFFERENT.contains(&(template, data.as_str()))) {
            (true, false) => {}
            (false, true) => different.push((template, data)),
            (true, true) => failures.push(format!("renders as Edge now: {template} {data}")),
            (false, false) => failures.push(format!("{template} {data}: {case}")),
        }
    }

    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(different.len(), DIFFERENT.len(), "{different:?}");
    assert!(cases.len() > 2_800);
}

#[test]
fn gives_the_globals_of_the_application_first() {
    View::add_property("truncate", "a property").ok();

    let html = View::render_raw("{{ truncate }} {{ excerpt('Hello world', 5) }}", ())
        .sync()
        .ok();

    View::remove_property("truncate");

    assert_eq!(html.as_deref(), Some("a property Hello..."));
}

#[test]
fn fails_without_showing_the_value() {
    let cases = [
        (
            "{{ camelCase(secret) }}",
            "camelCase() needs a text, not a number",
        ),
        (
            "{{ truncate(secret, 2) }}",
            "truncate() needs a text, not a number",
        ),
        (
            "{{ sentence(secret) }}",
            "sentence() needs a list, not a number",
        ),
        ("{{ toMs('9 parsecs') }}", "Invalid duration expression"),
        (
            "{{ ordinal('x') }}",
            "Cannot ordinalize invalid or infinite numbers",
        ),
    ];

    for (template, message) in cases {
        let error = View::render_raw(template, serde_json::json!({ "secret": 31_337 }))
            .sync()
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();

        assert!(error.starts_with(message), "{template}: {error}");
        assert!(
            !error.contains("31337") && !error.contains("parsecs"),
            "{error}"
        );
    }
}

#[test]
fn writes_the_html_a_function_gives_as_it_is() {
    View::add_function("icon", |name: String| Html::safe(format!("<i>{name}</i>")));
    View::add_function("icons", || {
        vec![Html::safe("<i>a</i>"), Html::safe("<i>b</i>")]
    });
    View::add_function("text", || "<i>x</i>");

    let html = View::render_raw(
        "{{ icon('star') }} {{ icons().join('') }} {{ icons()[1] }} {{ text() }}",
        (),
    )
    .sync()
    .ok();

    // A list of HTML joined is a text again, that `{{ }}` escapes (Edge writes
    // `[object Object]` for each item).
    assert_eq!(
        html.as_deref(),
        Some("<i>star</i> &lt;i&gt;a&lt;/i&gt;&lt;i&gt;b&lt;/i&gt; <i>b</i> &lt;i&gt;x&lt;/i&gt;")
    );
}

#[tokio::test]
async fn writes_the_html_an_async_function_gives_as_it_is() {
    View::add_function("badge", async |count: u32| {
        Html::safe(format!("<b>{count}</b>"))
    });

    let html = View::render_raw("{{ await badge(3) }}", ()).await.ok();

    assert_eq!(html.as_deref(), Some("<b>3</b>"));
}
