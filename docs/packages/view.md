# view

> Render HTML and text from templates.

- Crate: `athenna-view`
- In Rust: a port of Edge, with an interpreter of its expressions of our own
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [Views](../../crates/view/guide/views.md) and [Edge Templates](../../crates/view/guide/templates.md)

## Decisions

- The engine is Edge, ported to Rust (approved on 2026-12-26): the files are `.edge`, with the same tags, `{{ }}`, `{{{ }}}` and `{{-- --}}`. Edge is MIT, so the crate keeps its copyright notice. The cases of `fixtures/` of the Edge repository are the tests of conformance.
- The expressions of a template are the part of JavaScript that fits in a template, run by an interpreter of our own, not by a JavaScript engine (approved on 2026-12-26). What it does not implement does not exist, so a template cannot reach the process, the config nor the environment. In the templates of our projects: names, `a.b`, literals, `===`, `!`, `&&`, `||`, `+`, comparisons, the ternary, template strings, lists, `.format()` and `asset()`.
- `{{ }}` escapes HTML and `{{{ }}}` does not, as in Edge (approved on 2026-12-26).
- The templates live in `resources/views`, read when the application runs: once in production, again when the file changes in development (approved on 2026-12-26). A deploy ships the folder.
- The API is async: `View::render(name, data).await?`, `render_raw` and `render_raw_by_path`. `.sync()` renders without `.await` (approved on 2026-12-26).
- `View::render_raw(text, data).safe()` renders a text written by the users of an application, as a message saved by a customer (approved on 2026-12-26). It only sees the data it receives: no properties, no `@include`, `@component`, `@inject`, `@eval` nor `@let`, only the methods of a list, and limits of steps and of output. `View::validate_safe(text)` checks a text without rendering it. Its list of what is allowed is the one of the safe render of the JavaScript version of Athenna, so a text accepted by one is accepted by the other.
- `.safe()` also works with `View::render(name)` and `View::render_raw_by_path()` (approved on 2026-12-27).
- The methods of texts and lists read all their arguments as JavaScript does, with and without `.safe()` (approved on 2026-12-27).
- `add_property` gives a value to every template and `add_function` a function, as `asset()`. `add_tag` and `remove_tag` register a tag, written as a type with the trait `Tag` (approved on 2026-12-26).
- The view disks, the components and the templates in memory have `create_*`, `has_*` and `remove_*`.
- The config `view` has `disk`, `named_disks`, `properties` and `components`.
- `localeCompare()` orders texts with the collation of Unicode, from the crate `icu_collator`, and reads a locale and the options `numeric`, `sensitivity`, `caseFirst` and `ignorePunctuation`, as JavaScript (approved on 2026-12-27). Its data of every language adds about 1.2 MB to a release binary.
- Only one of our projects has many templates: 51 of the 63 are messages of text. The others only open the page of the frontend.

## Security

- `{{ }}` escapes HTML. Raw HTML needs `{{{ }}}`.
- A template only reaches the data it receives, the properties and the functions of the application: there is no `constructor`, `process` nor `Function`.
- `.safe()` also leaves out the properties and the other templates, and stops a template that runs too long or writes too much: 100 000 characters of template, 100 000 of output and 1 000 000 steps. The template is checked before the render, and the evaluator refuses again what is not in its list. `{{{ }}}` still writes HTML as it is.
- The name of a view stays inside its disk: a name with `..` or from the root is not found, also in `@include` and `@component`.
- A list turned into a text, and every helper that goes through a value, counts its work and stops at the limit of the text, so a list that holds itself cannot run without end.
- The errors of the data and of the arguments of a function or a tag never show the values.

## Performance and memory

- Each template is parsed once and kept. A render only runs the parsed tree over the data.
- In production, a file is read once. Out of production, it is read again when it changes.
- `@each` and the methods of a list go through it with no copy, so nested loops over a long list hold no memory.
- A render with `.await` that calls an async function or an async tag runs on a thread for blocking work of Tokio. Any other render runs where it is awaited.
- A render stops with an error before the end of the stack: templates, expressions and data nest only up to their limits.

## Handoffs

- To `database`: `.format()` of a date comes with the crate of dates. Until then, a date is formatted in Rust.
- To `artisan`: `make:view`. The templates of code of artisan use the view.
- To `vite`: `@vite` and `@viteReactRefresh`, as tags.
- To `http`: `response.view()`. To `mail`: the views of an email.
