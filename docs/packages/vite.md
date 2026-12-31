# vite

> Serve the frontend built with Vite.

- Crate: `athenna-vite`
- In Rust: our own, with `tokio::process` for the program that renders React
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [view](view.md)
- Optional: [http](http.md)
- Guide: [Asset Bundling](../../crates/vite/guide/vite.md)

## Decisions

- Vite stays, and not a bundler in Rust (approved on 2026-12-31): Vite 8 already bundles with Rolldown, whose Rust crates promise no compatibility between versions, and the plugins of React and Tailwind are JavaScript.
- Vite runs in a process of its own and writes its URL in `public/hot`, as in Laravel (approved on 2026-12-31). The file decides between the server and the build, so there is no option `dev`. `FastifyVite`, which ran Vite inside the application, needs a server in Node.js.
- `@vite(...)` and `@viteReactRefresh()` are tags, registered with `View::add_tag` (approved on 2026-12-26), and `asset()` is a function of the templates.
- Rendering React on the server is supported (approved on 2026-12-31): `React::render("createApp", args)` sends the name of the function and its arguments as JSON. The Vite server renders in development, and a Node.js process that the application keeps running renders in production, only in the applications that use it.
- `ssrEntrypoints` is an option of the npm plugin, and `npx vite build --ssr` writes one program with everything inside, in `build/ssr`, out of the public folder (approved on 2026-12-31).
- The tags of the build follow the order of the guide of Vite, with every level of `imports`. Node.js read only the first.
- The attributes given by a function are `Vite::script_attributes()` and `Vite::style_attributes()`, as a configuration only holds data.
- `vite.enabled` turns the tags off, for a test without a build.
- The preamble of React Refresh is a file of the Vite server, not an inline script, so the default `Content-Security-Policy` allows it.

## Security

- Every attribute of a tag is escaped, and a name that would leave its tag is not written.
- The policy of `http` allows the Vite server only while `public/hot` exists. A route with a policy of its own keeps it.
- The Vite server only renders the files of `ssrEntrypoints`, and refuses a request of a browser.
- An error of a component has the stack of JavaScript, and never the arguments.

## Performance and memory

- The manifest is read once, and again when its file changes.
- With `http`, the files with a hash in the name are cached by the browser for a year.
- One Node.js process renders, one component at a time. It starts at the first render, and again after it stops. A program that cannot start is tried once a second.

## Handoffs

- To `cli`: `cargo artisan serve --watch` may start `npx vite` too.
