# vite

> Serve the frontend built with Vite.

- Crate: `athenna-vite`
- Candidates in Rust: tower-http
- Depends on: [common](common.md), [config](config.md), [view](view.md)
- Optional: [http](http.md)

## Decisions

- In production it reads the manifest and serves the files.
- In development it points to the Vite server, which runs in Node.js.
- Rendering React on the server needs Node.js and is out of scope.

## Security

- Only the files of the build folder are served.

## Performance and memory

- Files with a hash in the name are cached by the browser for a year.

## To decide in the plan

- From `view` (approved on 2026-12-26): `@vite(...)` and `@viteReactRefresh()` are tags, registered with `View::add_tag`.
