# Views

> **TL;DR** Keep your HTML in `.edge` files inside `resources/views` and render them with
> `View::render()`, giving the name and the data. For templates that your users write, use
> `.safe()`, which reads only the data you give.

- [Introduction](#introduction)
- [Creating and Rendering Views](#creating-and-rendering-views)
    - [Nested View Directories](#nested-view-directories)
    - [Rendering Without Await](#rendering-without-await)
    - [View Disks](#view-disks)
- [Passing Data to Views](#passing-data-to-views)
    - [Sharing Data With All Views](#sharing-data-with-all-views)
    - [Sharing Functions With All Views](#sharing-functions-with-all-views)
- [Templates in Memory](#templates-in-memory)
- [Rendering a Text](#rendering-a-text)
- [Templates Written by Your Users](#templates-written-by-your-users)
    - [What a Safe Template May Use](#what-a-safe-template-may-use)
    - [Checking a Template Before Saving It](#checking-a-template-before-saving-it)
- [Configuration](#configuration)
- [Reading the Files Again](#reading-the-files-again)
- [Errors](#errors)

## Introduction

It would be hard to write a whole HTML page, or the body of an email, inside a Rust string.
Views keep that HTML in files of its own, in the `resources/views` folder. They are written
in [Edge](templates.md), a template language with `{{ }}` to write values and tags such as
`@if` and `@each`:

```html
<!-- resources/views/greeting.edge -->
<html>
    <body>
        <h1>Hello, {{ name }}</h1>
    </body>
</html>
```

You may render it with `View::render()`, giving the name of the view and its data:

```rust,no_run
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let html = View::render("greeting", json!({ "name": "Ana" })).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Creating and Rendering Views

A view is a file with the `.edge` extension in `resources/views`. Its name is its path
without the extension, so `resources/views/greeting.edge` is the view `greeting`.

### Nested View Directories

A view inside a folder uses `/` in its name. The file `resources/views/emails/welcome.edge`
is the view `emails/welcome`:

```rust,no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let html = View::render("emails/welcome", json!({ "name": "Ana" })).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A name always stays inside its folder: a name that starts with `/` or that has `..` is
never found, so a name that comes from a request cannot read other files of the server.

### Rendering Without Await

`.await` runs the render. Outside of an async function, `.sync()` runs it too:

```rust
# use athenna::prelude::*;
View::create_template("guide.views.sync", "Hello, {{ name }}");

let html = View::render("guide.views.sync", json!({ "name": "Ana" })).sync()?;

assert_eq!(html, "Hello, Ana");
# Ok::<(), Exception>(())
```

The only difference is the async functions of a template: `.sync()` cannot wait for them, so
a template that calls one fails. See [Sharing Functions With All Views](#sharing-functions-with-all-views).

### View Disks

A disk is another folder of views. A name with `disk::` reads the view from that disk, so
`admin::users` is the file `users.edge` of the disk `admin`. You may mount a disk in the
[configuration](#configuration), or with `View::create_view_disk()`:

```rust
# use athenna::prelude::*;
View::create_view_disk("guide_emails", "resources/emails");

assert!(View::has_view_disk("guide_emails"));

View::remove_view_disk("guide_emails");

assert!(!View::has_view_disk("guide_emails"));
```

A relative path is inside the folder where the application runs. The disk `default` is the
one of the names without `disk::`.

## Passing Data to Views

The data of a render is any value that `serde` writes as an object: a struct that derives
`Serialize`, a map, or `json!()`. Each field is a name the template may read:

```rust
# use athenna::prelude::*;
use serde::Serialize;

#[derive(Serialize)]
struct Profile {
    name: String,
    city: String,
}

View::create_template("guide.views.profile", "{{ name }} lives in {{ city }}");

let profile = Profile { name: "Ana".into(), city: "Lima".into() };
let html = View::render("guide.views.profile", profile).sync()?;

assert_eq!(html, "Ana lives in Lima");
# Ok::<(), Exception>(())
```

A view with no data receives `()`.

### Sharing Data With All Views

Sometimes every view needs the same value, as the name of your application.
`View::add_property()` gives a value to all of them. The data of a render comes first when
it has the same name:

```rust
# use athenna::prelude::*;
View::add_property("guide_site", "Athenna")?;
View::create_template("guide.views.footer", "Made with {{ guide_site }}");

assert_eq!(View::render("guide.views.footer", ()).sync()?, "Made with Athenna");

View::remove_property("guide_site");
# Ok::<(), Exception>(())
```

The properties of the [configuration](#configuration) are given the same way when the
application starts.

### Sharing Functions With All Views

`View::add_function()` gives a Rust function to every template. Its arguments are the types
that `serde` reads, as `String` or `i64`, and a missing one fits an `Option`:

```rust
# use athenna::prelude::*;
View::add_function("guide_asset", |path: String| format!("/assets/{path}"));
View::create_template("guide.views.asset", "<link href=\"{{ guide_asset('app.css') }}\">");

let html = View::render("guide.views.asset", ()).sync()?;

assert_eq!(html, "<link href=\"/assets/app.css\">");
# Ok::<(), Exception>(())
```

A function may also be async. The template waits for it with `await`, and only a render with
`.await` may call it:

```rust
# use athenna::prelude::*;
View::add_function("guide_double", async |number: i64| number * 2);

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let html = View::render_raw("{{ await guide_double(21) }}", ()).await?;

assert_eq!(html, "42");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A function that returns a `Result` stops the render with its error. A text that a function
returns is escaped by `{{ }}`. To return HTML that `{{ }}` writes as it is, return an
`Html`:

```rust
# use athenna::prelude::*;
View::add_function("guide_icon", |name: String| Html::safe(format!("<i class=\"{name}\"></i>")));

let html = View::render_raw("{{ guide_icon('star') }}", ()).sync()?;

assert_eq!(html, "<i class=\"star\"></i>");
# Ok::<(), Exception>(())
```

`View::remove_property()` removes a function too.

## Templates in Memory

A template does not need a file. `View::create_template()` keeps one in memory, under a
name that `View::render()` reads before the disks:

```rust
# use athenna::prelude::*;
View::create_template("guide.views.memory", "Hi, {{ name }}");
View::create_template("guide.views.memory", "Hello, {{ name }}"); // replaces it

assert!(View::has_template("guide.views.memory"));
assert_eq!(View::render("guide.views.memory", json!({ "name": "Ana" })).sync()?, "Hello, Ana");

View::remove_template("guide.views.memory");
# Ok::<(), Exception>(())
```

| Method | Description |
| --- | --- |
| `View::create_template(name, text)` | Keeps a template, replacing the one with the name |
| `View::create_template_by_path(name, path)` | Keeps the text of a file. A file that does not exist keeps nothing |
| `View::create_component(name, text)` | Keeps a template, and fails when the name is in use |
| `View::create_component_by_path(name, path)` | Keeps the text of a file, replacing the one with the name |
| `View::has_template(name)` | Whether a template in memory has the name |
| `View::remove_template(name)` | Removes it |

Components and templates are the same thing in memory: `View::has_component()` and
`View::remove_component()` work on both.

## Rendering a Text

`View::render_raw()` renders a text as a template, and `View::render_raw_by_path()` renders
the file of a path, read again each time:

```rust
# use athenna::prelude::*;
let html = View::render_raw("<h1>{{ title }}</h1>", json!({ "title": "Orders" })).sync()?;

assert_eq!(html, "<h1>Orders</h1>");
# Ok::<(), Exception>(())
```

These templates read everything a view reads, as the properties and the functions of the
application. Never render a text written by the users of your application this way. Use
`.safe()` for those.

## Templates Written by Your Users

Some applications let their users write templates, as the text of an email that a customer
edits. Such a text must not read what the application gives its own views, nor run for a
long time. `.safe()` renders it with its data alone:

```rust
# use athenna::prelude::*;
let text = "Hello, {{ user.name }}!\n@if(user.orders.length)\nYou have orders.\n@end";
let data = json!({ "user": { "name": "Ana", "orders": [7] } });

let html = View::render_raw(text, data).safe().sync()?;

assert_eq!(html, "Hello, Ana!\nYou have orders.");
# Ok::<(), Exception>(())
```

`.safe()` works with `View::render()` and `View::render_raw_by_path()` too, and with
`.await`.

### What a Safe Template May Use

| What | Accepted |
| --- | --- |
| Tags | `@if`, `@elseif`, `@else`, `@unless` and `@each`, with its `@else` |
| Output | `{{ }}`, `{{{ }}}` and `{{-- --}}` |
| Values | The names of its data, texts, numbers, `true`, `false`, `null`, template strings and lists |
| Access | `a.b`, `a?.b`, `a[0]`, and the `length` of texts and lists |
| Operators | `!`, `-`, `+`, `*`, `/`, `%`, the comparisons, `&&`, `\|\|`, `??` and `a ? b : c` |
| Text methods | `toUpperCase`, `toLowerCase`, `trim`, `includes`, `startsWith`, `endsWith`, `indexOf`, `slice` and `split` |
| List methods | `join`, `includes`, `indexOf`, `slice`, and `some` and `every` with `item => expression` |
| Functions | `String(value)` |

Anything else fails with `ViewError::SafeTemplate`: the properties and functions of the
application, the other tags (even yours), `@include` and the components, and names such as
`constructor`. A template stops too when it has more than 100 000 characters, writes more
than 100 000 characters, or takes more than 1 000 000 steps.

`{{{ }}}` writes HTML as it is, even with `.safe()`. If the output goes to a page, sanitize
it.

### Checking a Template Before Saving It

`View::validate_safe()` checks a template without rendering it, as when your user saves it.
Its error tells the line and what was not accepted:

```rust
# use athenna::prelude::*;
assert!(View::validate_safe("Hello, {{ user.name }}").is_ok());

let Err(ViewError::SafeTemplate { line, subject, .. }) = View::validate_safe("{{ name.repeat(9) }}")
else {
    unreachable!()
};

assert_eq!(line, 1);
assert_eq!(subject.as_deref(), Some("repeat()"));
```

The error has the status `422`, so a request that saves a template answers with it.

## Configuration

The section `view` of the configuration has the folder of the disk `default`, the other
disks, the properties of every view and the components:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn view() -> ViewConfig {
    ViewConfig {
        named_disks: ViewConfig::paths([("emails", "resources/emails")]),
        properties: ViewConfig::properties([("app_name", json!("Athenna"))]),
        ..ViewConfig::default()
    }
}

assert_eq!(Config::get::<ViewConfig>().named_disks["emails"], "resources/emails");
```

| Field | Description | Default |
| --- | --- | --- |
| `disk` | The folder of the disk `default` | `resources/views` |
| `named_disks` | The other disks, by name | None |
| `properties` | The values every view reads | None |
| `components` | The components, by name, with the path of their file | None |

`ViewProvider` reads this section when the application starts. The files of the components
are read then, and a missing one stops the start.

## Reading the Files Again

In production, each file is read and compiled once, at its first render, and kept. Out of
production, a file is read again when it changes, so you may edit a view and reload the page.
A deploy ships the `resources/views` folder with the application.

## Errors

Every error is a `ViewError`:

| Error | When |
| --- | --- |
| `NotFound` | No file of a disk and no template in memory has the name |
| `AlreadyExists` | `View::create_component()` with a name in use |
| `Template` | A mistake in the template, with its file, line and column |
| `Data` | The data is not an object, or is nested more than 128 levels deep |
| `Read` | The file of a template cannot be read |
| `SafeTemplate` | A template with `.safe()` used something it may not, or passed a limit |
| `Stopped` | A render with `.await` stopped because its runtime shut down |
