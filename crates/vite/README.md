# athenna-vite

> Serve frontends built with Vite.

Part of the [Athenna Framework](https://athenna.io). The tags `@vite()` and
`@viteReactRefresh()` and the function `asset()` load the frontend in a template: from the
Vite server while it runs, and from the files of `npx vite build` without it. `React` renders
React in the server, with Node.js.

```rust,no_run
use athenna_common::prelude::*;
use athenna_view::prelude::*;
use athenna_vite::prelude::*;

let element = React::render("createApp", ("/home", json!({ "name": "Ana" }))).await?;
let html = View::render("index", json!({ "element": element })).await?;
```

The npm package `@athenna/vite` has the plugin of Vite that this crate needs.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-vite = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["vite"] }
```
