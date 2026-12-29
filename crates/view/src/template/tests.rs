//! Templates against the fixtures of Edge, in `tests/fixtures`, and against the output of
//! Edge itself, in `tests/oracle.json`.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::{Value as Json, json};

use super::{At, PartialError, Partials, Template, TemplateError, compile, render};
use crate::engine::eval::{Budget, Globals};
use crate::engine::globals::javascript;
use crate::engine::value::{Collector, Value};
use crate::wait::Wait;

const _: fn() = || {
    fn shared<T: Send + Sync>() {}

    shared::<Template>();
};

/// The templates of `@include`, read from `tests/fixtures`, as Edge does in its tests.
struct Fixtures;

impl Partials for Fixtures {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        let file = if name.ends_with(".edge") {
            name.to_string()
        } else {
            format!("{name}.edge")
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(&file);
        let source = std::fs::read_to_string(&path)
            .map_err(|_| PartialError::Missing(format!("Cannot resolve \"{file}\"")))?;

        compile(&source, &file)
            .map(Arc::new)
            .map_err(PartialError::Template)
    }
}

fn render_json(template: &Template, data: &Json) -> Result<String, TemplateError> {
    render_mode(template, data, false)
}

/// Render as `.sync()` does when `sync`, else as `.await` does.
fn render_mode(template: &Template, data: &Json, sync: bool) -> Result<String, TemplateError> {
    let _collector = Collector::start();
    let state = match data {
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (Arc::from(key.as_str()), Value::from_json(value)))
            .collect(),
        _ => Default::default(),
    };

    let mut budget = Budget::default();

    budget.sync = sync;

    render(
        template,
        state,
        Globals::new(javascript),
        &mut budget,
        Rc::new(Fixtures),
        Wait::Here,
    )
}

fn render_raw(source: &str, data: &Json) -> Result<String, String> {
    let template = compile(source, "eval.edge").map_err(|error| error.message)?;

    render_json(&template, data).map_err(|error| error.message)
}

/// The lines of a text, as the fixtures of Edge compare them.
fn lines(text: &str) -> Vec<&str> {
    text.trim()
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect()
}

#[test]
fn renders_the_fixtures_of_edge() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
    let mut directories: Vec<_> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    let mut rendered = 0;

    directories.sort();

    for directory in directories {
        let name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();

        let source = read(&directory.join("index.edge"));
        let data: Json =
            serde_json::from_str(&read(&directory.join("index.json"))).unwrap_or(json!({}));
        let expected = read(&directory.join("index.txt"));
        // What Edge writes with `render()`, where it differs from `renderSync()`: a slot
        // called without `await` is a promise there.
        let awaited = std::fs::read_to_string(directory.join("index.async.txt"))
            .unwrap_or_else(|_| expected.clone());

        for (sync, expected) in [(true, &expected), (false, &awaited)] {
            let output = compile(&source, &format!("{name}/index.edge"))
                .and_then(|template| render_mode(&template, &data, sync));

            match output {
                Ok(output) => assert_eq!(lines(&output), lines(expected), "{name} {sync}"),
                Err(error) => unreachable!("{name} {sync}: {error:?}"),
            }
        }

        rendered += 1;
    }

    assert_eq!(rendered, 60);
}

#[test]
fn renders_tags_as_edge() {
    let cases: Vec<Json> = match serde_json::from_str(include_str!("../../tests/oracle.json")) {
        Ok(cases) => cases,
        Err(error) => unreachable!("{error}"),
    };
    let mut checked = 0;

    for case in &cases {
        let template = case["template"].as_str().unwrap_or_default();
        let tags = template.contains('@') || template.contains("{{--");

        if !tags
            || template.contains("html.")
            || template.contains("truncate(")
            || template.contains("$filename")
        {
            continue;
        }

        let result = render_raw(template, &case["data"]);

        match (case["output"].as_str(), case["error"].as_str()) {
            (Some(output), _) => assert_eq!(result.as_deref(), Ok(output), "{template}"),
            (None, Some(error)) => assert_eq!(result, Err(error.to_string()), "{template}"),
            _ => unreachable!("{template}: the case has no output"),
        }

        checked += 1;
    }

    assert!(checked >= 20, "only {checked} cases checked");
}

#[test]
fn renders_blocks_with_names_of_their_own() {
    let data = json!({ "items": [1, 2], "user": { "name": "Ana" } });

    let cases = [
        // Edge fails with `name is not defined`: its `@let` is a `let` of JavaScript, gone
        // after the block, but Edge still reads the name as one of the block. Here the name
        // after the block is the one of the data.
        (
            "@if(true)\n@let(name = 'Lima')\n{{ name }}\n@end\n{{ name }}",
            "Lima\nundefined",
        ),
        (
            "@let(name = 'Lima')\n@if(true)\n@assign(name = 'Ana')\n@end\n{{ name }}",
            "Ana",
        ),
        (
            "@each(item in items)\n@let(double = item * 2)\n{{ double }}\n@end\n{{ double }}",
            "2\n4\nundefined",
        ),
        (
            "@each(item in items)\n{{ item }}\n@end\n{{ item }}",
            "1\n2\nundefined",
        ),
        (
            "@each((value, key) in user)\n{{ key }}={{ value }}\n@end",
            "name=Ana",
        ),
        ("@unless(missing)\nyes\n@else\nno\n@end", "yes"),
        ("@unless(user)\nno\n@elseif(items)\nitems\n@end", "items"),
        ("@if(false)\na\n@elseif(false)\nb\n@else\nc\n@end", "c"),
        ("@each(item in [])\n{{ item }}\n@else\nnone\n@end", "none"),
        ("@each(item in {})\n{{ item }}\n@else\nnone\n@end", "none"),
        ("@@if(user)\nhi\n@end", "@if(user)\nhi@endif"),
        ("\n\n@if(true)\n  a\n@end\n\n", "\n  a\n"),
        ("{{ 1 }}\r\n{{ 2 }}\r\n", "1\n2"),
        ("@{{{ name }}}", "{{{ name }}}"),
        ("@if(user)\n{{ user.name }}\n@endif", "Ana"),
    ];

    for (template, output) in cases {
        assert_eq!(
            render_raw(template, &data).as_deref(),
            Ok(output),
            "{template}"
        );
    }
}

#[test]
fn tells_where_a_template_is_wrong() {
    let error = |source: &str| match compile(source, "users/show.edge") {
        Ok(template) => match render_json(&template, &json!({})) {
            Ok(output) => unreachable!("{source} gave {output}"),
            Err(error) => error,
        },
        Err(error) => error,
    };

    let wrong = error("line 1\n{{ user.name }}");
    assert_eq!(
        wrong.message,
        "Cannot read properties of undefined (reading 'name')"
    );
    assert_eq!((&*wrong.filename, wrong.line), ("users/show.edge", 2));

    let wrong = error("one\ntwo {{ (a +) }}");
    assert_eq!(wrong.message, "Unexpected token \")\"");
    assert_eq!((wrong.line, wrong.column), (2, 11));

    let wrong = error("{{\n  user.\n}}");
    assert_eq!((wrong.line, wrong.column), (3, 0));

    let wrong = error("@if(a, b)\nx\n@end");
    assert_eq!(
        wrong.message,
        "\"a, b\" is not a valid argument type for the @if tag"
    );

    let wrong = error("@else\nx");
    assert_eq!(wrong.message, "@else must be inside @if, @unless or @each");

    let wrong = error("@if(a)\nx\n@else\ny\n@else\nz\n@end");
    assert_eq!(wrong.message, "@else cannot come after @else");

    let wrong = error("@each(item of items)\nx\n@end");
    assert_eq!(wrong.message, "Unexpected token \"of\"");

    let wrong = error("@each(user.name in items)\nx\n@end");
    assert_eq!(
        wrong.message,
        "invalid left hand side \"MemberExpression\" expression for the @each tag"
    );

    let wrong = error("@let(user.name = 1)");
    assert_eq!(wrong.message, "Invalid variable name for the @let tag");

    let wrong = error("@assign(user)");
    assert_eq!(wrong.message, "Invalid expression for the @assign tag");

    let wrong = error("@if(a)\nno end");
    assert_eq!(wrong.message, "Unclosed tag if");
}

#[test]
fn stops_before_the_stack_ends() {
    let thread = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let deep = format!(
                "{}{{{{ 1 }}}}\n{}",
                "@if(true)\n".repeat(64),
                "@end\n".repeat(64)
            );

            assert_eq!(
                render_raw(&deep, &json!({})).map(|output| output.trim().to_string()),
                Ok("1".into())
            );

            let deeper = format!("{}x\n{}", "@if(true)\n".repeat(65), "@end\n".repeat(65));

            assert_eq!(
                render_raw(&deeper, &json!({})),
                Err("The tag if is nested too deeply".into())
            );

            // A template that includes itself, inside the deepest blocks.
            let blocks = format!(
                "{}@include('self')\n{}",
                "@each(item in [1])\n".repeat(64),
                "@end\n".repeat(64)
            );
            let blocks: &'static str = Box::leak(blocks.into_boxed_str());
            let recursion = Memory(Box::leak(Box::new([("self", blocks)])));
            let Ok(template) = compile("@include('self')", "eval.edge") else {
                unreachable!()
            };
            let _collector = Collector::start();
            let mut budget = Budget::default();
            let output = render(
                &template,
                IndexMap::new(),
                Globals::new(javascript),
                &mut budget,
                Rc::new(recursion),
                Wait::Here,
            );

            assert_eq!(
                output.map_err(|error| error.message),
                Err("Maximum call stack size exceeded".into())
            );

            // The deepest blocks, with a function that calls itself in every way a template
            // can call a function.
            for call in [
                "1 + self(self, n - 1)",
                "[n].map(item => 1 + self(self, item - 1))[0]",
                "[n].reduce((total, item) => total + self(self, item - 1), 1)",
                "[n, n].sort((a) => self(self, a - 1)).length",
                "'x'.replace('x', () => self(self, n - 1))",
                "(({ a = self(self, n - 1) }) => a)({})",
                "`${self(self, n - 1)}`",
                "[n].filter(item => self(self, item - 1)).length",
            ] {
                let recursion = format!(
                    "{}{{{{ ((f) => f(f, 100000))((self, n) => n <= 0 ? 0 : {call}) }}}}\n{}",
                    "@each(item in [1])\n".repeat(64),
                    "@end\n".repeat(64),
                );

                assert_eq!(
                    render_raw(&recursion, &json!({})),
                    Err("Maximum call stack size exceeded".into()),
                    "{call}"
                );
            }
        });

    assert!(thread.is_ok_and(|thread| thread.join().is_ok()));
}

#[test]
fn limits_what_a_render_writes() {
    let _collector = Collector::start();
    let template = compile("@each(item in items)\n{{ item }}\n@end", "eval.edge");
    let Ok(template) = template else {
        unreachable!()
    };
    let items = Value::array((0..1000_i64).map(Value::from).collect());
    let state = [(Arc::from("items"), items)].into_iter().collect();
    let mut budget = Budget::new(None, 100);
    let output = render(
        &template,
        state,
        Globals::new(javascript),
        &mut budget,
        Rc::new(Fixtures),
        Wait::Here,
    );

    assert_eq!(
        output.map_err(|error| error.message),
        Err("Invalid string length".into())
    );
}

/// Templates of `@include` kept in memory, read once as the loader of the views does.
struct Memory(&'static [(&'static str, &'static str)]);

thread_local! {
    static READ: std::cell::RefCell<std::collections::HashMap<usize, Arc<Template>>> =
        std::cell::RefCell::default();
}

impl Partials for Memory {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        let Some((_, source)) = self.0.iter().find(|(partial, _)| *partial == name) else {
            return Err(PartialError::Missing(format!(
                "The view or component {name} cannot be found."
            )));
        };
        let key = source.as_ptr().addr();

        if let Some(template) = READ.with(|read| read.borrow().get(&key).cloned()) {
            return Ok(template);
        }

        let template = compile(source, name)
            .map(Arc::new)
            .map_err(PartialError::Template)?;

        READ.with(|read| read.borrow_mut().insert(key, template.clone()));

        Ok(template)
    }
}

const PARTIALS: Memory = Memory(&[
    ("name", "{{ name }}"),
    ("item", "[{{ item }}-{{ index }}]"),
    ("assign", "@assign(total = (total || 0) + 1)"),
    ("let", "@let(secret = 'x')\n{{ secret }}"),
    ("local", "@assign(item = 'changed')\n{{ item }}"),
    ("self", "@include('self')"),
    ("broken", "line one\n{{ user.name }}"),
    ("lines", "\nA\n"),
    ("mutate", "@eval(user.name = 'Lima')"),
    ("wrong", "one\ntwo {{ (a +) }}"),
]);

fn render_with_partials(source: &str, data: &Json) -> Result<String, TemplateError> {
    let template = compile(source, "eval.edge")?;
    let _collector = Collector::start();
    let state = match data {
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (Arc::from(key.as_str()), Value::from_json(value)))
            .collect(),
        _ => Default::default(),
    };

    render(
        &template,
        state,
        Globals::new(javascript),
        &mut Budget::default(),
        Rc::new(PARTIALS),
        Wait::Here,
    )
}

#[test]
fn includes_templates_as_edge() {
    let data = json!({ "name": "Ana", "items": [1, 2], "user": { "name": "Ana" } });
    let render = |source: &str| render_with_partials(source, &data).map_err(|error| error.message);

    // The outputs of Edge.
    let cases = [
        ("@include('name')", Ok("Ana")),
        (
            "@each((item, index) in items)\n@include('item')\n@end",
            Ok("[1-0]\n[2-1]"),
        ),
        ("@let(name = 'Lima')\n@include('name')", Ok("Lima")),
        (
            "@include('assign')\n@include('assign')\n{{ total }}",
            Ok("\n2"),
        ),
        ("@include('let')\n{{ secret }}", Ok("x\nundefined")),
        (
            "@each(item in items)\n@include('local')\n{{ item }}\n@end",
            Ok("changed\n1\nchanged\n2"),
        ),
        ("@include('self')", Err("Maximum call stack size exceeded")),
        ("a@include('lines')b", Ok("a@include('lines')b")),
        ("@include('lines')", Ok("A")),
        ("x\n@include('lines')\ny", Ok("x\nA\n\ny")),
        ("@include('mutate')\n{{ user.name }}", Ok("Lima")),
        (
            "@include(['name'])",
            Err("\"['name']\" is not a valid argument type for the @include tag"),
        ),
        (
            "@include('na' + 'me')",
            Err("\"'na' + 'me'\" is not a valid argument type for the @include tag"),
        ),
        (
            "@includeIf(true)",
            Err("\"true\" is not a valid argument type for the @includeIf tag"),
        ),
        (
            "@includeIf(true, 'name', 'x')",
            Err("@includeIf expects a total of 2 arguments"),
        ),
        ("@includeIf(false, 'name')", Ok("")),
        (
            "@includeIf(name, ['name'])",
            Err("\"ArrayExpression\" is not a valid 2nd argument type for the @includeIf tag"),
        ),
        ("@include(name ? 'name' : 'item')", Ok("Ana")),
        ("@include(missing || 'name')", Ok("Ana")),
        ("@include(`na${'me'}`)", Ok("Ana")),
        (
            "@include('missing')",
            Err("The view or component missing cannot be found."),
        ),
    ];

    for (source, output) in cases {
        assert_eq!(
            render(source),
            output.map(String::from).map_err(String::from),
            "{source}"
        );
    }
}

#[test]
fn tells_the_template_of_a_mistake_in_an_include() {
    let error = render_with_partials("first\n@include('broken')", &json!({}));
    let Err(error) = error else { unreachable!() };

    // The message of Edge.
    assert_eq!(
        error.message,
        "Cannot read properties of undefined (reading 'name')"
    );
    assert_eq!((&*error.filename, error.line), ("broken", 2));

    let error = render_with_partials("first\n@include('wrong')", &json!({}));
    let Err(error) = error else { unreachable!() };

    assert_eq!(error.message, "Unexpected token \")\"");
    assert_eq!(
        (&*error.filename, error.line, error.column),
        ("wrong", 2, 11)
    );

    let error = render_with_partials("first\n@include('missing')", &json!({}));
    let Err(error) = error else { unreachable!() };

    assert_eq!((&*error.filename, error.line), ("eval.edge", 2));
}

#[test]
fn waits_as_edge_where_a_value_is_not_a_promise() {
    let data = json!({ "n": 2, "list": [1, 2] });

    // The outputs of Edge.
    assert_eq!(
        render_raw("@if(await n)\nyes\n@end", &data),
        Ok("yes".into())
    );
    assert_eq!(
        render_raw("@each(x in await list)\n{{ x }}\n@end", &data),
        Ok("1\n2".into())
    );
    assert_eq!(
        render_raw("@let(x = await n)\n{{ x }}", &data),
        Ok("2".into())
    );
    assert_eq!(
        render_raw("@include(await 'lines')", &data),
        Err("\"await 'lines'\" is not a valid argument type for the @include tag".into())
    );
}

#[test]
fn tells_where_the_first_await_of_a_template_is() {
    let awaits = |source: &str| compile(source, "eval.edge").map(|template| template.awaits);

    assert_eq!(awaits("{{ n }}"), Ok(None));
    assert_eq!(awaits("{{ 'await' }}"), Ok(None));
    assert_eq!(
        awaits("one\n@if(false)\n{{ await n }}\n@end\n{{ await n }}"),
        Ok(Some(At { line: 3, column: 2 }))
    );
    assert_eq!(
        awaits("{{ `${await n}` }}"),
        Ok(Some(At { line: 1, column: 2 }))
    );
}

/// Templates in memory by their names, read on each `@include` and `@component`.
struct Templates(std::collections::HashMap<String, String>);

impl Partials for Templates {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        match self.0.get(name) {
            Some(source) => compile(source, name)
                .map(Arc::new)
                .map_err(PartialError::Template),
            None => Err(PartialError::Missing(format!(
                "The view or component {name} cannot be found."
            ))),
        }
    }
}

/// Render a case of `oracle-components.json`.
fn render_case(case: &Json, sync: bool) -> Result<String, TemplateError> {
    let templates = case["templates"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, source)| {
            (
                name.clone(),
                source.as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let template = compile(case["template"].as_str().unwrap_or_default(), "eval.edge")?;
    let _collector = Collector::start();
    let state = match &case["data"] {
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (Arc::from(key.as_str()), Value::from_json(value)))
            .collect(),
        _ => Default::default(),
    };
    let mut budget = Budget::default();

    budget.sync = sync;

    render(
        &template,
        state,
        Globals::new(javascript),
        &mut budget,
        Rc::new(Templates(templates)),
        Wait::Here,
    )
}

/// The cases of `oracle-components.json` where the port differs from Edge on purpose, and
/// in which render: `async`, `sync` or `both`.
const DIFFERENT: &[(&str, &str)] = &[
    // A slot runs when it is called, so its error stops the render. Edge gives a promise
    // that fails later, and nothing waits for it.
    ("error in slot unawaited", "async"),
    // The message is the one of the loader of the views.
    ("missing component", "both"),
    // The values of the attributes are escaped, so a value cannot close its quotes.
    ("props toAttrs", "both"),
    // Edge puts the whole defaults in the classes when their `class` is a text.
    ("props merge class string", "both"),
    // Edge reads `@!component({ a: 1 })` as a block of JavaScript.
    ("component bad name", "both"),
    // The data and the props win over the globals of JavaScript, as `Math`.
    ("props overrides globals", "both"),
    // Edge writes the stacks with `String.replace`, which reads `$&` and `$'` as patterns.
    ("dollar in stack", "both"),
];

#[test]
fn renders_components_and_stacks_as_edge() {
    let cases: Vec<Json> =
        match serde_json::from_str(include_str!("../../tests/oracle-components.json")) {
            Ok(cases) => cases,
            Err(error) => unreachable!("{error}"),
        };
    let mut differences = Vec::new();

    for case in &cases {
        let name = case["name"].as_str().unwrap_or_default();

        for (sync, mode) in [(false, "async"), (true, "sync")] {
            let output = render_case(case, sync);
            let expected = &case[mode];
            let same = match (&output, expected) {
                (Ok(output), Json::String(expected)) => output == expected,
                (Err(error), Json::Object(expected)) => {
                    // The message of `.sync()` names `.await` instead of the async mode.
                    let message = error.message.replace(
                        "Make sure to render the template with .await before using an await expression",
                        "Make sure to render template in async mode before using await expression",
                    );

                    message == expected["error"]
                        && *error.filename == expected["filename"]
                        && error.line == expected["line"]
                }
                _ => false,
            };
            let different = DIFFERENT
                .iter()
                .any(|(case, modes)| *case == name && (*modes == "both" || *modes == mode));

            if same == different {
                differences.push(format!("{name} ({mode}): {output:?} / {expected}"));
            }
        }
    }

    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// Templates in memory that say when the render let them go.
struct Watched(Templates, Arc<std::sync::atomic::AtomicBool>);

impl Partials for Watched {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        self.0.partial(name)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.1.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn forgets_the_slots_when_the_render_ends() {
    // Each slot holds its `$slots`, which holds the slot: the render empties them.
    for (source, component) in [
        ("@component('a')\nHi\n@end", "{{ await $slots.main() }}"),
        // The slot kept in the context of the template that wrote the component.
        (
            "@component('a')\nHi\n@end\n{{ await $context.slot() }}",
            "@eval($context.slot = $slots.main)\n@let(keep = $slots)",
        ),
        // A slot that writes another component with a slot.
        (
            "@component('a')\n@component('a')\nHi\n@end\n@end",
            "{{ await $slots.main() }}",
        ),
    ] {
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let templates = Templates([("a".to_string(), component.to_string())].into());
        let partials = Rc::new(Watched(templates, dropped.clone()));
        let template = compile(source, "eval.edge");
        let Ok(template) = template else {
            unreachable!("{source}")
        };
        let output = {
            let _collector = Collector::start();

            render(
                &template,
                IndexMap::new(),
                Globals::new(javascript),
                &mut Budget::default(),
                partials,
                Wait::Here,
            )
        };

        assert!(output.is_ok_and(|output| output.contains("Hi")), "{source}");
        assert!(
            dropped.load(std::sync::atomic::Ordering::SeqCst),
            "{source}"
        );
    }
}
