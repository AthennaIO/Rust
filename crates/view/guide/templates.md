# Edge Templates

> **TL;DR** Edge is HTML with `{{ }}` to write values, which are always escaped, and tags
> such as `@if` and `@each`. Split a page into pieces with `@component`, and write tags of
> your own when you need them.

- [Introduction](#introduction)
- [Displaying Data](#displaying-data)
    - [HTML Escaping](#html-escaping)
    - [Comments](#comments)
    - [Writing Braces as Text](#writing-braces-as-text)
- [Expressions](#expressions)
    - [Helpers](#helpers)
- [Tags](#tags)
    - [If Statements](#if-statements)
    - [Loops](#loops)
    - [Variables](#variables)
    - [Including Templates](#including-templates)
- [Components](#components)
    - [Props](#props)
    - [Slots](#slots)
    - [Components as Tags](#components-as-tags)
- [Stacks](#stacks)
- [Custom Tags](#custom-tags)
    - [Block Tags](#block-tags)
    - [Async Tags](#async-tags)

## Introduction

The [views](views.md) of Athenna are written in [Edge](https://edgejs.dev), a template
language: HTML with `{{ }}` to write values and tags that start with `@`, as `@if` and
`@each`:

```rust
use athenna::prelude::*;

let template = "@each(user in users)\n- {{ user.name }}\n@end";
let html = View::render_raw(template, json!({ "users": [{ "name": "Ana" }, { "name": "Lima" }] }))
    .sync()?;

assert_eq!(html, "- Ana\n- Lima");
# Ok::<(), Exception>(())
```

## Displaying Data

`{{ }}` writes the value of an expression. A value that is not there writes `undefined`, as
in JavaScript, and a list writes its items joined by commas:

```rust
# use athenna::prelude::*;
let html = View::render_raw("{{ name }} {{ missing }} {{ tags }}", json!({ "name": "Ana", "tags": ["a", "b"] }))
    .sync()?;

assert_eq!(html, "Ana undefined a,b");
# Ok::<(), Exception>(())
```

### HTML Escaping

`{{ }}` escapes HTML, so a value can never write a tag of its own. To write HTML as it is,
use `{{{ }}}`:

```rust
# use athenna::prelude::*;
let data = json!({ "bio": "<b>Hi</b>" });

assert_eq!(View::render_raw("{{ bio }}", data.clone()).sync()?, "&lt;b&gt;Hi&lt;/b&gt;");
assert_eq!(View::render_raw("{{{ bio }}}", data).sync()?, "<b>Hi</b>");
# Ok::<(), Exception>(())
```

Only use `{{{ }}}` with HTML that you trust.

### Comments

A comment is written between `{{--` and `--}}`, and the output never has it:

```rust
# use athenna::prelude::*;
assert_eq!(View::render_raw("{{-- a note --}}Hello", ()).sync()?, "Hello");
# Ok::<(), Exception>(())
```

### Writing Braces as Text

Some frontend libraries also use `{{ }}`. An `@` before them, or before a tag, writes them
as text:

```rust
# use athenna::prelude::*;
assert_eq!(View::render_raw("@{{ name }}", ()).sync()?, "{{ name }}");
# Ok::<(), Exception>(())
```

## Expressions

The expressions of a template are the part of JavaScript that fits in a template: names,
`a.b`, `a?.b`, `a[0]`, texts, numbers, lists, objects, template strings, the operators, the
ternary, arrow functions and the methods of texts, lists and numbers, as `name.toUpperCase()`
and `users.map(user => user.name)`. They read and compare values as JavaScript does:

```rust
# use athenna::prelude::*;
let data = json!({ "users": [{ "name": "Ana", "admin": true }, { "name": "Lima", "admin": false }] });
let html = View::render_raw("{{ users.filter(user => user.admin).map(user => user.name).join(', ') }}", data)
    .sync()?;

assert_eq!(html, "Ana");
# Ok::<(), Exception>(())
```

A template only reaches its data, the [properties and functions](views.md#sharing-data-with-all-views)
of the application, and the helpers below. There is no `process`, no `constructor` and no
`Function`, so a template cannot reach the environment nor the files of the server.

### Helpers

Every template has the helpers of Edge:

| Helper | Description |
| --- | --- |
| `truncate(text, length)` | Cuts a text to a length, at a whole word, adding `...` |
| `excerpt(text, length)` | As `truncate`, removing the HTML tags first |
| `nl2br(text)` | Writes each line break as `<br>` |
| `camelCase`, `snakeCase`, `dashCase`, `pascalCase`, `capitalCase`, `sentenceCase`, `dotCase`, `noCase`, `titleCase` | Change the case of a text |
| `pluralize(word, count)` | The plural of a word |
| `sentence(list)` | Joins a list as `a, b, and c` |
| `prettyMs(ms)` and `toMs(text)` | A time as `1h`, and back |
| `prettyBytes(bytes)` and `toBytes(text)` | A size as `1KB`, and back |
| `ordinal(number)` | `1st`, `2nd`, `3rd` |
| `html.escape(text)`, `html.safe(text)` | Escapes a text, or marks it as HTML |
| `html.classNames(value)`, `html.attrs(value)` | Writes the classes or the attributes of an element |
| `js.stringify(value)` | A value as JavaScript, safe inside a `<script>` |
| `inspect(value)` | Shows a value, to find a mistake |

```rust
# use athenna::prelude::*;
let html = View::render_raw("{{ sentence(['Ana', 'Lima', 'Rio']) }}, {{ ordinal(2) }}", ()).sync()?;

assert_eq!(html, "Ana, Lima, and Rio, 2nd");
# Ok::<(), Exception>(())
```

A property or a function of the application with the same name comes first.

## Tags

A tag starts with `@` at the start of its line. A tag with children ends with `@end`.

### If Statements

`@if`, `@elseif`, `@else` and `@unless`:

```rust
# use athenna::prelude::*;
let template = "@if(orders > 10)\nMany\n@elseif(orders)\nSome\n@else\nNone\n@end";

assert_eq!(View::render_raw(template, json!({ "orders": 3 })).sync()?, "Some");
# Ok::<(), Exception>(())
```

`@unless(value)` is `@if(!value)`.

### Loops

`@each` goes through a list, a text or an object. It may also name the index, or the key of
an object, and its `@else` runs when there is nothing to go through:

```rust
# use athenna::prelude::*;
let template = "@each((user, index) in users)\n{{ index + 1 }}. {{ user }}\n@else\nNo users\n@end";

assert_eq!(View::render_raw(template, json!({ "users": ["Ana", "Lima"] })).sync()?, "1. Ana\n2. Lima");
assert_eq!(View::render_raw(template, json!({ "users": [] })).sync()?, "No users");
# Ok::<(), Exception>(())
```

### Variables

`@let` names a value for the rest of the template, and `@assign` changes it:

```rust
# use athenna::prelude::*;
let template = "@let(total = 0)\n@each(price in prices)\n@assign(total = total + price)\n@end\nTotal: {{ total }}";
let html = View::render_raw(template, json!({ "prices": [10, 20] })).sync()?;

assert_eq!(html.trim(), "Total: 30");
# Ok::<(), Exception>(())
```

`@eval(expression)` runs an expression and writes nothing, as `@eval(items.push(4))`.

### Including Templates

`@include` writes another view in its place, with the same data. `@includeIf` writes it
only when its test is true:

```rust
# use athenna::prelude::*;
View::create_template("guide.templates.header", "<h1>{{ title }}</h1>");

let template = "@include('guide.templates.header')\n@includeIf(admin, 'guide.templates.header')";

assert_eq!(View::render_raw(template, json!({ "title": "Orders", "admin": false })).sync()?, "<h1>Orders</h1>");
# Ok::<(), Exception>(())
```

## Components

A component is a view used as a piece of another one, with data and children of its own.
`@component` writes it with its props, and the children between the tag and its `@end` are
its main slot:

```rust
# use athenna::prelude::*;
View::create_template("guide.templates.alert", "<div class=\"{{ type }}\">{{{ await $slots.main() }}}</div>");

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let template = "@component('guide.templates.alert', { type: 'error' })\nSaved\n@end";

assert_eq!(View::render_raw(template, ()).await?, "<div class=\"error\">Saved</div>");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Props

Inside a component, its props are names, as `type` above, and `$props` has the methods of
Edge: `$props.get('type')`, `$props.has('type')`, `$props.only([...])`, `$props.except([...])`,
`$props.merge(defaults)` and `$props.toAttrs()`, which writes them as HTML attributes with
their values escaped.

### Slots

A component may have other slots than `main`, written with `@slot('name')` inside its
children:

```rust
# use athenna::prelude::*;
View::create_template(
    "guide.templates.card",
    "<h2>{{{ await $slots.title() }}}</h2>{{{ await $slots.main() }}}",
);

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let template = "@component('guide.templates.card')\n@slot('title')\nOrders\n@end\nNo orders yet\n@end";

assert_eq!(View::render_raw(template, ()).await?, "<h2>Orders</h2>No orders yet");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A slot waits for its children with `await`, so a template with slots renders with `.await`.

### Components as Tags

Every view in the `components` folder of a disk is a tag too. The file
`components/button.edge` is `@button()`, with children up to its `@end`, or `@!button()`,
with none:

```html
@!button({ text: 'Save' })

@button({ type: 'submit' })
    Save
@end
```

A file in a folder is written with a dot, as `@!form.input()`, and a file of another disk
with its name first, as `@!admin.panel()`. A name with dashes, as `user-card.edge`, is
written in camel case, as `@!userCard()`.

## Stacks

A stack collects pieces of HTML from the whole template, as the scripts that each component
needs, and writes them in one place. `@stack('name')` marks the place and `@pushTo('name')`
adds a piece. `@pushOnceTo('name')` adds its piece only the first time the template passes
it, as in a loop or in a component used many times:

```rust
# use athenna::prelude::*;
let template = "@stack('scripts')\n@each(n in [1, 2])\n@pushOnceTo('scripts')\n<script src=\"/app.js\"></script>\n@end\n@end";

assert_eq!(View::render_raw(template, ()).sync()?.trim(), "<script src=\"/app.js\"></script>");
# Ok::<(), Exception>(())
```

## Custom Tags

You may write tags of your own. A tag is a type that implements `Tag`: it reads its
arguments, already calculated, and writes its output. `tag.write()` escapes HTML and
`tag.write_raw()` does not:

```rust
# use athenna::prelude::*;
struct Money;

impl Tag for Money {
    fn render(&self, tag: &mut TagCall) -> Result<()> {
        let cents: i64 = tag.argument(0)?;

        tag.write(&format!("$ {}.{:02}", cents / 100, cents % 100));

        Ok(())
    }
}

View::add_tag("guideMoney", Money);

assert_eq!(View::render_raw("@guideMoney(1990)", ()).sync()?, "$ 19.90");
# Ok::<(), Exception>(())
```

`View::remove_tag()` removes a tag, even one of Edge. A component with the same name as a
tag wins over it.

### Block Tags

A tag with children returns `true` from `block()`, ends with `@end`, and reads its children
with `tag.children()`:

```rust
# use athenna::prelude::*;
struct Shout;

impl Tag for Shout {
    fn block(&self) -> bool {
        true
    }

    fn render(&self, tag: &mut TagCall) -> Result<()> {
        let children = tag.children()?;

        tag.write_raw(&children.to_uppercase());

        Ok(())
    }
}

View::add_tag("guideShout", Shout);

assert_eq!(View::render_raw("@guideShout()\nhello\n@end", ()).sync()?, "HELLO");
# Ok::<(), Exception>(())
```

A tag without arguments, written as `@name`, returns `false` from `seekable()`. A tag that
returns `true` from `no_new_line()` removes the line break after it.

### Async Tags

A tag that waits for something, as a query, implements `AsyncTag`, with an `async fn
render`. It runs only in a render with `.await`:

```rust
# use athenna::prelude::*;
struct Visits;

impl AsyncTag for Visits {
    async fn render(&self, tag: &mut TagCall) -> Result<()> {
        let visits = 42; // Read it from the database here...

        tag.write(&visits.to_string());

        Ok(())
    }
}

View::add_tag("guideVisits", Visits);

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
assert_eq!(View::render_raw("@guideVisits()", ()).await?, "42");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```
