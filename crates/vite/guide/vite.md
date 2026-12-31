# Asset Bundling

> **TL;DR** Name the files of your frontend in `vite.config.js` and put `@vite` in your
> template. You get reload while you develop, small files with a hash in production, and
> React rendered in the server when you want it.

- [Introduction](#introduction)
- [Installation](#installation)
    - [Configuring Vite](#configuring-vite)
    - [Running Vite](#running-vite)
- [Loading Your Scripts and Styles](#loading-your-scripts-and-styles)
    - [React](#react)
    - [Images and Other Files](#images-and-other-files)
    - [Tags in Rust](#tags-in-rust)
- [Server-Side Rendering](#server-side-rendering)
    - [Creating the Entrypoint](#creating-the-entrypoint)
    - [Rendering in a Controller](#rendering-in-a-controller)
    - [When a Component Fails](#when-a-component-fails)
    - [Deploying With Node.js](#deploying-with-nodejs)
- [Configuration](#configuration)
    - [Attributes of the Tags](#attributes-of-the-tags)
    - [Using a CDN](#using-a-cdn)
- [Content Security Policy](#content-security-policy)
- [Browser Cache](#browser-cache)
- [Testing](#testing)

## Introduction

[Vite](https://vite.dev) builds the frontend of your application: it bundles your
TypeScript, your React components and your CSS into a few small files for production, and
shows each change in the browser at once while you develop.

Athenna connects your templates to Vite. You name the files of your frontend, and the page
receives the right tags, both while you develop and in production.

## Installation

Enable the feature `vite` of Athenna, and install the npm packages. Vite needs Node.js:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["core", "http", "view", "vite"] }
```

```shell
npm install --save-dev vite @athenna/vite @vitejs/plugin-react
```

### Configuring Vite

Create the file `vite.config.js` with the athenna plugin. The `entrypoints` are the files
that your pages load, and the browser reloads when a file of `reload` changes:

```js
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import athenna from '@athenna/vite/plugins/client'

export default defineConfig({
  plugins: [
    athenna({
      entrypoints: ['resources/app/app.tsx'],
      reload: ['resources/views/**/*.edge']
    }),
    react()
  ]
})
```

### Running Vite

While you develop, run your application in one terminal and Vite in another:

```shell
cargo run -- serve
```

```shell
npx vite
```

Vite writes its URL in the file `public/hot` and deletes it when it stops. While the file
exists, your pages load the frontend from Vite. Without it, they load the files of the last
build, so there is nothing to configure for production. Build the frontend before each
deploy:

```shell
npx vite build
```

Both `public/hot` and `public/assets` are written by Vite, so add them to `.gitignore`.

## Loading Your Scripts and Styles

Use the tag `@vite` in the `<head>` of your template, with the paths of your entrypoints:

```html
<!DOCTYPE html>
<html>
    <head>
        @vite(['resources/app/app.css', 'resources/app/app.ts'])
    </head>
</html>
```

In production, the page also receives the CSS that your scripts import. While you develop,
that CSS arrives with the script, so the page may show without style for an instant. List
the CSS file in `@vite` to avoid it, as in the example.

### React

Add `@viteReactRefresh()` before `@vite`, so your components keep their state when you edit
them:

```html
@viteReactRefresh()
@vite(['resources/app/app.tsx'])
```

It writes nothing in production. React only keeps the state when a file exports nothing but
components, so leave functions such as `createApp()` in a file of their own.

### Images and Other Files

The function `asset()` gives the URL of a file that Vite built:

```html
<link rel="icon" href="{{ asset('resources/app/favicon.svg') }}">
```

Vite only builds what your frontend imports. When a file is used only in a template, import
it in an entrypoint:

```js
import.meta.glob(['./images/**', './favicon.svg'])
```

### Tags in Rust

`Vite` has the same in Rust, for a page that does not come from a template:

```rust
use athenna::prelude::*;

# Config::set("vite.manifest_file", "../vite/tests/fixtures/manifest.json")?;
let tags = Vite::tags(["resources/app/admin.ts"])?;
let logo = Vite::asset("resources/app/logo.png")?;

assert_eq!(tags, r#"<script type="module" src="/public/assets/admin-Zx81Kq0w.js"></script>"#);
assert_eq!(logo, "/public/assets/logo-Dk3Pq9Za.png");
# Ok::<(), Exception>(())
```

## Server-Side Rendering

A page of React arrives empty, and its content only shows after the JavaScript runs. With
server-side rendering the page arrives with its HTML, which helps search engines and shows
the content sooner. React then takes over the same HTML in the browser.

### Creating the Entrypoint

List the file that renders in `ssrEntrypoints`:

```js
athenna({
  entrypoints: ['resources/app/root.tsx'],
  ssrEntrypoints: ['resources/app/app.tsx']
})
```

It exports a function that returns your application. The function receives the arguments
that you send from Rust:

```tsx
// resources/app/app.tsx
import { App } from './pages/app'

export function createApp(url: string, props: { name: string }) {
  return <App url={url} {...props} />
}
```

In the browser, `hydrateRoot()` takes over the HTML. It must render the same component with
the same data:

```tsx
// resources/app/root.tsx
import { createApp } from './app'
import { hydrateRoot } from 'react-dom/client'

const root = document.getElementById('root')!

hydrateRoot(root, createApp(location.pathname, JSON.parse(root.dataset.props!)))
```

### Rendering in a Controller

Call `React::render()` with the name of the function and its arguments, and give the HTML to
your template:

```rust,no_run
use athenna::prelude::*;

async fn home(ctx: Context) -> Result<Response> {
    let props = json!({ "name": "Ana" });
    let element = React::render("createApp", (ctx.request.base_url(), &props)).await?;

    ctx.response.view("index", json!({ "element": element, "props": props.to_string() })).await
}
```

```html
<div id="root" data-props="{{ props }}">{{{ element }}}</div>
```

The arguments go to JavaScript as JSON. Send them as a tuple, as `(url, props)`, as a list,
as `json!([url])`, or `()` for none. The `{{{ }}}` writes the HTML of React as it is, which is
safe because React escapes the data of your components.

`React::render()` uses the first file of `ssrEntrypoints`. Use `React::render_from()` for
another one:

```rust,no_run
# use athenna::prelude::*;
# async fn admin() -> Result<()> {
let element = React::render_from("resources/app/admin.tsx", "createApp", ()).await?;
# Ok(())
# }
```

### When a Component Fails

An error of a component is a `ViteError::Render`, with the stack of JavaScript in its
message. Like any other error, `?` answers the request with a 500. You may also answer the
page without the HTML and let the browser render it:

```rust,no_run
# use athenna::prelude::*;
# async fn home() -> Result<()> {
let element = React::render("createApp", ("/",)).await.unwrap_or_default();
# Ok(())
# }
```

In that case the browser has nothing to take over, so use `createRoot()` instead of
`hydrateRoot()` when the element is empty.

### Deploying With Node.js

Build the program that renders after the frontend:

```shell
npx vite build && npx vite build --ssr
```

It goes to `build/ssr`. Ship that folder with your application, and install Node.js 20 or
newer in the server. You do not need `node_modules`.

Athenna starts the program at the first render and keeps it running. It starts again if it
stops, and it ends with your application. What your components log goes to the error output
of the application. While you develop, the Vite server renders, so there is nothing to build.

## Configuration

The default values match the ones of the plugin. Create a `#[config]` function only to
change something:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn vite() -> ViteConfig {
    ViteConfig {
        build_directory: "public/build".into(),
        assets_url: "/public/build".into(),
        ..ViteConfig::default()
    }
}
# assert_eq!(Config::get::<ViteConfig>().assets_url, "/public/build");
```

Change `buildDirectory` and `assetsUrl` of the plugin to the same values. The options of
`ssr` choose the program, the Node.js that runs it and how long a render may take, 10
seconds by default:

```rust
# use athenna::prelude::*;
Config::set("vite.ssr.node", "/usr/local/bin/node")?;
Config::set("vite.ssr.timeout", 3.seconds())?;
# Ok::<(), Exception>(())
```

### Attributes of the Tags

`script_attributes` and `style_attributes` are written in every tag, and the second argument
of `@vite` only in the tags of that call:

```html
@vite(['resources/app/app.ts'], { 'data-turbo-track': 'reload' })
```

To choose them by the file, give a function when your application boots:

```rust
# use athenna::prelude::*;
# Config::set("vite.manifest_file", "../vite/tests/fixtures/manifest.json")?;
Vite::script_attributes(|asset| {
    ViteConfig::attributes([("async", asset.src.ends_with("admin.ts"))])
});

assert!(Vite::tags(["resources/app/admin.ts"])?.contains(" async "));
# Ok::<(), Exception>(())
```

### Using a CDN

Upload `public/assets` to your CDN and set its URL in `assets_url`, here and in the plugin:

```rust
# use athenna::prelude::*;
# Config::set("vite.manifest_file", "../vite/tests/fixtures/manifest.json")?;
Config::set("vite.assets_url", "https://cdn.example.com/assets")?;

assert!(Vite::asset("resources/app/logo.png")?.starts_with("https://cdn.example.com/assets/"));
# Ok::<(), Exception>(())
```

Allow the CDN in the [Content Security Policy](../../http/guide/security-headers.md) too.

## Content Security Policy

The [default policy](../../http/guide/security-headers.md) of Athenna only allows scripts of
your own site. While Vite runs, Athenna also allows its server, and takes it away when Vite
stops. A route with a policy of its own keeps it, so allow the URL of Vite there yourself.

If your policy uses nonces, give them to both tags. The scripts and the styles each receive
their own:

```html
@viteReactRefresh({ nonce })
@vite(['resources/app/app.tsx'], { nonce })
```

```rust,no_run
# use athenna::prelude::*;
async fn home(ctx: Context) -> Result<Response> {
    let nonce = ctx.response.csp_nonce();

    ctx.response.view("index", json!({ "nonce": nonce })).await
}
```

Vite answers pages of `localhost`. If you open your application at another address, allow it
in `server.cors` of your Vite configuration.

## Browser Cache

Vite puts a hash in the name of each file, as `app-B1cD2eF3.js`, and a new build has new
names. Athenna lets the browsers keep those files for a year. The other files of `public`
follow `http.static_files.cache`.

The files are read when your application starts, so restart it after a build, as a deploy
does.

## Testing

A test that renders a page fails when the frontend was not built. Turn the tags off to test
only your application:

```rust
# use athenna::prelude::*;
Config::set("vite.enabled", false)?;

assert_eq!(Vite::tags(["resources/app/app.tsx"])?, "");
# Ok::<(), Exception>(())
```

`React::render()` gives an empty text too, so the test needs no Node.js.
