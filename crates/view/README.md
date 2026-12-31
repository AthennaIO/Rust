# athenna-view

> Render HTML templates.

Part of the [Athenna Framework](https://athenna.io). Views are the `.edge` files of
`resources/views`, written in [Edge](https://edgejs.dev): `{{ }}` writes a value with its
HTML escaped, and tags such as `@if`, `@each` and `@component` build the page. The
expressions of a template run in an interpreter of this crate, so a template reaches its
data and what the application gives it, and nothing else. `.safe()` renders a template
written by the users of an application, with its data alone and within limits.

```rust
use athenna_view::prelude::*;
use serde_json::json;

View::create_template("greeting", "@if(user)\n  Hello, {{ user.name }}!\n@end");

let html = View::render("greeting", json!({ "user": { "name": "Ana" } })).sync()?;
let text = View::render_raw("Hi, {{ name }}", json!({ "name": "Lima" })).safe().sync()?;
```

In an async function, `.await` runs the render: `View::render("emails/welcome", data).await?`.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-view = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["view"] }
```

Edge is MIT licensed: see [LICENSE-EDGE.md](LICENSE-EDGE.md).
