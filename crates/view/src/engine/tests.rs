//! The engine against the output of Edge itself, in `tests/oracle.json`.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::escape;
use super::eval::{Budget, Globals, MAX_TEXT, Scope, eval};
use super::globals::javascript;
use super::parser::parse_expression;
use super::value::{Collector, Value};

/// Render the `{{ }}` and `{{{ }}}` of a line, as Edge does, without tags.
fn render(template: &str, data: &Json) -> Result<String, String> {
    let _collector = Collector::start();
    let state = match data {
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (Arc::from(key.as_str()), Value::from_json(value)))
            .collect(),
        _ => Default::default(),
    };
    let scope = Scope::new(state, Globals::new(javascript));
    let mut budget = Budget::default();
    let mut output = String::new();
    let mut rest = template;

    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);

        let raw = rest[start..].starts_with("{{{");
        let (open, close) = if raw { ("{{{", "}}}") } else { ("{{", "}}") };
        let after = &rest[start + open.len()..];
        let end = after.find(close).ok_or("unclosed mustache")?;
        let expr = parse_expression(&after[..end]).map_err(|error| error.message)?;
        let value = eval(&expr, &scope, &mut budget)?;

        match value {
            Value::Safe(text) if !raw => output.push_str(&text),
            value if raw => output.push_str(&value.to_js_string()),
            value => output.push_str(&escape(&value.to_js_string())),
        }

        rest = &after[end + close.len()..];
    }

    output.push_str(rest);

    Ok(output)
}

/// Where this engine writes something else than Edge, on purpose.
const DIFFERENT: &[(&str, &str)] = &[
    // Edge refuses `{ a: 1 }` right after `{{`, a quirk of how it reads mustaches.
    (
        "{{ [1, 2] }}|{{ [] }}|{{ [null, 1] }}|{{ { a: 1 } }}",
        "1,2||,1|[object Object]",
    ),
    (
        "{{{ [1, [2, 3]] }}}|{{{ { a: 1 } }}}|{{{ null }}}|{{{ missing }}}",
        "1,2,3|[object Object]|null|undefined",
    ),
    (
        "{{ [] ? 'y' : 'n' }}|{{ {} ? 'y' : 'n' }}|{{ '' ? 'y' : 'n' }}|{{ '0' ? 'y' : 'n' }}|{{ 0 ? 'y' : 'n' }}",
        "y|y|n|y|n",
    ),
];

/// What the oracle has that a later part of the port covers.
fn later(template: &str) -> bool {
    let tags = template
        .lines()
        .any(|line| line.trim_start().starts_with('@'));
    let edge_globals = ["html.", "truncate(", "$filename", "{{--", "@{{"];

    tags || edge_globals.iter().any(|global| template.contains(global))
}

#[test]
fn writes_what_edge_writes() {
    let cases: Vec<Json> = match serde_json::from_str(include_str!("../../tests/oracle.json")) {
        Ok(cases) => cases,
        Err(error) => unreachable!("{error}"),
    };
    let mut checked = 0;

    for case in &cases {
        let template = case["template"].as_str().unwrap_or_default();

        if later(template) {
            continue;
        }

        let result = render(template, &case["data"]);
        let different = DIFFERENT.iter().find(|(source, _)| *source == template);

        match (different, case["output"].as_str(), case["error"].as_str()) {
            (Some((_, ours)), ..) => assert_eq!(result.as_deref(), Ok(*ours), "{template}"),
            (None, Some(output), _) => assert_eq!(result.as_deref(), Ok(output), "{template}"),
            (None, None, Some(error)) => match result {
                Err(ours)
                    if error.starts_with("Unexpected token") || ours.contains(error.trim_end()) => {
                }
                other => unreachable!("{template}: Edge fails with {error}, this gives {other:?}"),
            },
            _ => unreachable!("{template}: the case has no output"),
        }

        checked += 1;
    }

    assert!(checked >= 50, "only {checked} cases checked");
}

#[test]
fn runs_expressions_as_javascript() {
    let data = json!({
        "user": { "name": "Ana", "tags": ["a", "b"] },
        "items": [3, 1, 2],
        "big": 9_007_199_254_740_993_u64,
        "id": 9_007_199_254_740_993_i64,
    });

    let cases = [
        ("{{ id }}", "9007199254740993"),
        ("{{ id + 1 }}", "9007199254740994"),
        (
            "{{ 'a' < 'b' }}|{{ 'B' < 'a' }}|{{ null >= 0 }}|{{ undefined < 1 }}",
            "true|true|true|false",
        ),
        (
            "{{ (x => x * 2)(4) }}|{{ ((...all) => all.length)(1, 2, 3) }}",
            "8|3",
        ),
        ("{{ (({ name, ...rest }) => rest.tags)(user) }}", "a,b"),
        (
            "{{ (([first, , third = 9]) => first + third)([1, 2]) }}",
            "10",
        ),
        ("{{ user.name = 'Lima' }}|{{ user.name }}", "Lima|Lima"),
        ("{{ count = 1, count += 2 }}|{{ count }}", "3|3"),
        ("{{ items.push(4) }}|{{ items }}", "4|3,1,2,4"),
        ("{{ [...items, ...'ab'] }}", "3,1,2,a,b"),
        (
            "{{ JSON.stringify({ ...user, 1: true }) }}",
            "{&quot;1&quot;:true,&quot;name&quot;:&quot;Ana&quot;,&quot;tags&quot;:[&quot;a&quot;,&quot;b&quot;]}",
        ),
        (
            "{{ [10, 9, 1].sort() }}|{{ [3, undefined, 1].sort() }}",
            "1,10,9|1,3,",
        ),
        // A function that is not consistent gives some order, as in JavaScript.
        ("{{ [1, 2, 3].sort(() => 1).length }}", "3"),
        ("{{ 'a-b'.replace('-', (match) => match + match) }}", "a--b"),
        (
            "{{ 'é😀x'.indexOf('x') }}|{{ 'é😀x'.at(-1) }}|{{ 'abc'.at(-4) }}",
            "3|x|undefined",
        ),
        (
            "{{ (0.000001234).toString() }}|{{ (255.5).toString(16) }}|{{ (-7).toString(2) }}",
            "0.000001234|ff.8|-111",
        ),
        (
            "{{ Math.max() }}|{{ Math.min(1, 'x') }}|{{ Math.sign(-3) }}",
            "-Infinity|NaN|-1",
        ),
        (
            "{{ parseInt('0x1A') }}|{{ parseInt('z', 36) }}|{{ parseFloat('.5abc') }}|{{ parseInt('') }}",
            "26|35|0.5|NaN",
        ),
        ("{{ decodeURIComponent('a%20b%C3%A9') }}", "a bé"),
        (
            "{{ Object.fromEntries([['a', 1]]).a }}|{{ Object.assign({ a: 1 }, { b: 2 }).b }}",
            "1|2",
        ),
        (
            "{{ typeof Math.max }}|{{ typeof (() => 1) }}|{{ Math.max.name }}",
            "function|function|max",
        ),
        ("{{ user?.missing?.() }}|{{ items?.[1] }}", "undefined|1"),
        (
            "{{ 'name' in user }}|{{ 1 in items }}|{{ 5 in items }}",
            "true|true|false",
        ),
        (
            "{{ [1, [2, [3, [4]]]].flat(2).length }}|{{ [1, 2].flatMap(x => [x, x]) }}",
            "4|1,1,2,2",
        ),
        (
            "{{ items.findLast(x => x > 1) }}|{{ items.findLastIndex(x => x > 5) }}",
            "2|-1",
        ),
        (
            "{{ `${1}${'a'}` }}|{{ 'x'.padEnd(3, 'ab') }}|{{ 'ab'.repeat(0) }}",
            "1a|xab|",
        ),
    ];

    for (template, output) in cases {
        assert_eq!(render(template, &data).as_deref(), Ok(output), "{template}");
    }
}

#[test]
fn fails_as_javascript() {
    let data = json!({ "user": { "name": "Ana" } });

    let cases = [
        (
            "{{ user.address.city }}",
            "Cannot read properties of undefined (reading 'city')",
        ),
        ("{{ user.name.foo() }}", "user.name.foo is not a function"),
        ("{{ user.save() }}", "user.save is not a function"),
        ("{{ missing() }}", "missing is not a function"),
        (
            "{{ [].reduce((a, b) => a) }}",
            "Reduce of empty array with no initial value",
        ),
        ("{{ 'x'.repeat(-1) }}", "Invalid count value: -1"),
        (
            "{{ (1).toFixed(101) }}",
            "toFixed() digits argument must be between 0 and 100",
        ),
        ("{{ [...1] }}", "1 is not iterable"),
        (
            "{{ JSON.parse('{') }}",
            "EOF while parsing an object at line 1 column 1 in JSON",
        ),
        ("{{ decodeURIComponent('%E0%A4%A') }}", "URI malformed"),
        (
            "{{ 'a' in 'abc' }}",
            "Cannot use 'in' operator to search for 'a' in abc",
        ),
    ];

    for (template, error) in cases {
        assert_eq!(render(template, &data), Err(error.into()), "{template}");
    }
}

#[test]
fn reads_nothing_but_the_data() {
    let data = json!({ "user": { "name": "Ana" } });

    for template in [
        "{{ typeof process }}",
        "{{ typeof globalThis }}",
        "{{ typeof require }}",
        "{{ typeof user.constructor }}",
        "{{ typeof user.__proto__ }}",
        "{{ typeof ''.constructor }}",
        "{{ typeof [].constructor }}",
        "{{ typeof (() => 1).constructor }}",
        "{{ typeof user['constructor'] }}",
        "{{ typeof Math.constructor }}",
    ] {
        assert_eq!(
            render(template, &data).as_deref(),
            Ok("undefined"),
            "{template}"
        );
    }

    assert_eq!(
        render(
            "{{ ''.constructor.constructor('return process')() }}",
            &data
        ),
        Err("Cannot read properties of undefined (reading 'constructor')".into())
    );
}

#[test]
fn stops_before_the_stack_ends() {
    // The stack of a worker thread of tokio, in a build without optimizations.
    let thread = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let data = json!({});
            let recursion =
                "{{ ((f) => f(f, 100000))((self, n) => n <= 0 ? 0 : 1 + self(self, n - 1)) }}";

            assert_eq!(
                render(recursion, &data),
                Err("Maximum call stack size exceeded".into())
            );

            let deep =
                "{{ JSON.stringify(Array.from('x'.repeat(100000)).reduce((list) => [list], [])) }}";

            assert_eq!(
                render(deep, &data),
                Err("The value is nested too deeply to convert to JSON".into())
            );

            let cycle = "{{ (list => (list.push(list), list))([1]) }}";

            assert_eq!(render(cycle, &data).as_deref(), Ok("1,"));
        });

    assert!(thread.is_ok_and(|thread| thread.join().is_ok()));
}

#[test]
fn limits_what_a_render_makes() {
    let data = json!({});
    let mut budget = Budget::new(Some(1_000), MAX_TEXT);
    let scope = Scope::new(Default::default(), Globals::new(javascript));
    let expr = parse_expression("Array.from('x'.repeat(5000)).map(x => x)");

    let Ok(expr) = expr else { unreachable!() };

    assert_eq!(
        eval(&expr, &scope, &mut budget).map(|value| value.to_js_string()),
        Err("The template ran for too long".into())
    );

    let mut budget = Budget::new(None, 100);
    let expr = parse_expression("'x'.repeat(101)");
    let Ok(expr) = expr else { unreachable!() };

    assert_eq!(
        eval(&expr, &scope, &mut budget).map(|value| value.to_js_string()),
        Err("Invalid string length".into())
    );

    drop(data);
}

#[test]
fn limits_the_functions_that_walk_through_a_value() {
    // A list that holds the same list 20 times, 30 times: 20^30 items to walk through, and
    // 20^5 in the 5 levels `inspect` writes.
    let nested = format!("{}[1]{}", "f(".repeat(30), ")".repeat(30));
    let twenty = vec!["a"; 20].join(", ");
    let walk = |call: &str| format!("(f => {call}({nested}))(a => [{twenty}])");
    let globals = Globals::new(|name| javascript(name).or_else(|| super::edge::global(name)));
    let scope = Scope::new(Default::default(), globals);

    for call in [
        "JSON.stringify",
        "js.stringify",
        "html.classNames",
        "inspect",
    ] {
        let Ok(expr) = parse_expression(&walk(call)) else {
            unreachable!("{call}")
        };
        let start = std::time::Instant::now();
        let mut budget = Budget::new(Some(100_000), MAX_TEXT);

        assert_eq!(
            eval(&expr, &scope, &mut budget).map(|value| value.to_js_string().len()),
            Err("The template ran for too long".into()),
            "{call}"
        );

        // Without a count of steps, the limit of the text stops it.
        let mut budget = Budget::new(None, 1 << 20);

        assert_eq!(
            eval(&expr, &scope, &mut budget).map(|value| value.to_js_string().len()),
            Err("Invalid string length".into()),
            "{call}"
        );

        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "{call}"
        );
    }
}

#[test]
fn limits_the_texts_made_from_values() {
    // A list that holds the same list 20 times, 30 times: its text has no end.
    let nested = format!("{}[1]{}", "f(".repeat(30), ")".repeat(30));
    let twenty = vec!["a"; 20].join(", ");
    let globals = Globals::new(|name| javascript(name).or_else(|| super::edge::global(name)));
    let scope = Scope::new(Default::default(), globals);

    for call in [
        "String(v)",
        "`${v}`",
        "v + ''",
        "v.join()",
        "v.toString()",
        "v == 'x'",
        "v < 'x'",
        "[v].sort()",
        "sentence([v, v])",
        "html.escape(v)",
        "html.safe(v)",
        "html.attrs({ a: v })",
        "html.attrs({ class: v })",
        "nl2br(v)",
    ] {
        let source = format!("(v => {call})((f => {nested})(a => [{twenty}]))");
        let Ok(expr) = parse_expression(&source) else {
            unreachable!("{call}")
        };
        let start = std::time::Instant::now();
        let mut budget = Budget::new(None, 1 << 16);
        // As a render writes what it gives, and fails at the next step after a text that
        // passed the limit.
        let result = eval(&expr, &scope, &mut budget)
            .and_then(|value| budget.text(value.to_js_string().len()))
            .and_then(|()| budget.charge(1));

        assert_eq!(result, Err("Invalid string length".into()), "{call}");
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "{call}"
        );
    }

    // Each `inspect()` escapes the HTML of the one inside it, which grows with each call.
    let inspected = format!("(g => {}'&<'{})(inspect)", "g(".repeat(10), ")".repeat(10));
    let Ok(expr) = parse_expression(&inspected) else {
        unreachable!()
    };

    assert!(eval(&expr, &scope, &mut Budget::new(None, 1 << 16)).is_ok());
    assert_eq!(
        eval(&expr, &scope, &mut Budget::new(None, 1 << 10)).map(|_| ()),
        Err("Invalid string length".into())
    );

    // The limit is the one of each render: a render after it writes again.
    let mut budget = Budget::new(None, 1 << 16);
    let Ok(expr) = parse_expression("String([1, [2, 3]])") else {
        unreachable!()
    };

    assert_eq!(
        eval(&expr, &scope, &mut budget).map(|value| value.to_js_string()),
        Ok("1,2,3".into())
    );
}
