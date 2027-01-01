# CORS and Security Headers

> **TL;DR** Security headers are on in every answer, a JSON with only the three that protect
> it and the rest with all of them, and CORS is closed until you open it. Both live in the
> section `http` of the configuration, so you only change what your application needs.

- [Introduction](#introduction)
- [CORS](#cors)
    - [Allowing Origins](#allowing-origins)
    - [Preflight Requests](#preflight-requests)
    - [Cookies and Credentials](#cookies-and-credentials)
    - [Limiting CORS to Some Paths](#limiting-cors-to-some-paths)
    - [CORS Options](#cors-options)
- [Security Headers](#security-headers)
    - [Pages and JSON](#pages-and-json)
    - [Changing the Headers](#changing-the-headers)
    - [Headers of a Route or a Group](#headers-of-a-route-or-a-group)
    - [Headers of One Answer](#headers-of-one-answer)
    - [Turning the Headers Off](#turning-the-headers-off)
- [Content Security Policy](#content-security-policy)
    - [Building a Policy](#building-a-policy)
    - [Reporting Without Blocking](#reporting-without-blocking)
    - [Nonces](#nonces)
    - [Nonces in Views](#nonces-in-views)

## Introduction

Browsers protect your users with rules that the headers of your answers may loosen or
tighten. CORS says which other sites may call your application from their JavaScript, and
the security headers tell the browser what a page may load, who may show it in a frame and
that the site only works over `https`. Athenna sends the security headers on every answer,
errors included, keeps CORS closed until you open it, and you only change what your
application needs.

## CORS

When a page of `https://app.example.com` calls `https://api.example.com` with `fetch`, the
request is cross-origin, and the browser only gives the answer to the page when the answer
says that the origin of the page may read it. CORS is closed by default: no answer says so,
and no page of another site may read the answers of your application. The browser still
sends some of these requests, so keep your forms safe with [CSRF protection](csrf.md).

### Allowing Origins

You may open CORS by listing the origins that may call your application in
`http.cors.origins`:

```rust standalone_crate
use athenna::prelude::*;

# fn main() -> Result<()> {
Config::set("http.cors.origins", ["https://app.example.com", "https://*.example.org"])?;
# Ok(())
# }
```

Each entry of `origins` may be:

| Entry | Allows |
| --- | --- |
| `*` | Any origin. |
| `https://app.example.com` | This origin, without a difference of case. |
| `https://*.example.org` | Every origin that matches, where `*` is any text: `https://shop.example.org`, but not `https://example.org`. |

When that is not enough, `http.cors.origin_patterns` takes regular expressions, and each one
must match the whole origin:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.cors.origin_patterns", [r"https://pr-\d+\.preview\.example\.com"])?;
# Ok(())
# }
```

An allowed origin receives `Access-Control-Allow-Origin`: `*` when `origins` has `*`, or
else the origin itself, with `Vary: Origin` so a cache never gives the answer of one origin
to another. An origin that is not allowed receives no header of CORS, and its browser keeps
the answer from the page. A request without `Origin`, as one of your own pages or of another
server, receives none either:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("http.cors.origins", ["https://app.example.com"])?;
Route::get("/api/orders", async |ctx: Context| ctx.response.send(json!([])));

let request = TestRequest::new();

request
    .get("/api/orders")
    .header("Origin", "https://app.example.com")
    .await
    .assert_status_code(200)
    .assert_header_contains(json!({
        "access-control-allow-origin": "https://app.example.com",
        "vary": "Origin",
    }));

let other = request.get("/api/orders").header("Origin", "https://other.example.net").await;

assert_eq!(other.header("access-control-allow-origin"), None);
# Ok(())
# }
```

Errors have the headers of CORS too, as a 404 or a 500, so the page can read what went
wrong.

### Preflight Requests

Before some requests, as a `PATCH` or one with an `Authorization` header, the browser asks
first with an `OPTIONS` request, the preflight. Athenna answers it with a 204 by itself,
before your routes and their middlewares, so you need no `OPTIONS` route, and no middleware
of yours refuses it:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("http.cors.origins", ["https://app.example.com"])?;
Config::set("http.cors.max_age", 10.minutes())?;
Route::patch("/api/orders/:id", async |ctx: Context| ctx.response.send(json!({})));

TestRequest::new()
    .options("/api/orders/7")
    .header("Origin", "https://app.example.com")
    .header("Access-Control-Request-Method", "PATCH")
    .header("Access-Control-Request-Headers", "authorization, content-type")
    .await
    .assert_status_code(204)
    .assert_header_contains(json!({
        "access-control-allow-origin": "https://app.example.com",
        "access-control-allow-methods": "PATCH",
        "access-control-allow-headers": "authorization, content-type",
        "access-control-max-age": "600",
    }));
# Ok(())
# }
```

By default, the answer allows the method and the headers that the browser asked for. When
you list them in `http.cors.methods` and `http.cors.allowed_headers`, the lists are sent as
they are, and the browser refuses what is not in them. An origin that is not allowed
receives the 204 without any header of CORS, so its browser stops there:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
Config::set("http.cors.origins", ["https://app.example.com"])?;

TestRequest::new()
    .options("/api/orders/7")
    .header("Origin", "https://other.example.net")
    .header("Access-Control-Request-Method", "PATCH")
    .await
    .assert_status_code(204)
    .assert_header_not_contains_key("access-control-allow-origin")
    .assert_header_not_contains_key("access-control-allow-methods");
# Ok(())
# }
```

A preflight never counts for the [rate limit](rate-limiting.md). While CORS is closed, or for
a path out of [`http.cors.paths`](#limiting-cors-to-some-paths), an `OPTIONS` request reaches
your routes like any other request.

### Cookies and Credentials

A page sends its cookies to another site only when it asks for it, as with
`credentials: 'include'` in `fetch`, and the browser gives it the answer only with
`Access-Control-Allow-Credentials: true`. You may send that header by turning
`http.cors.credentials` on:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.cors.origins", ["https://app.example.com"])?;
Config::set("http.cors.credentials", true)?;
# Ok(())
# }
```

Browsers refuse `*` with credentials, so with `credentials` a `*` in `origins` answers with
the origin of the request. Any site could then call your application with the cookies of
your users, so list your origins instead.

### Limiting CORS to Some Paths

CORS covers every path by default. You may limit it to some with `http.cors.paths`, where `*`
is any text:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.cors.paths", ["/api/*"])?;
Config::set("http.cors.origins", ["https://app.example.com"])?;
# Ok(())
# }
```

The other paths receive no header of CORS, and their preflights reach your routes. The
options of `http.cors` are the same for every path that it covers.

### CORS Options

These are the options of `http.cors`, the struct `HttpCors`:

| Option | Default | Description |
| --- | --- | --- |
| `enabled` | `true` | Answer cross-origin requests. With `false`, no answer has a header of CORS. |
| `origins` | none | The origins that may call the application: `*`, an origin, or a pattern with `*`. |
| `origin_patterns` | none | Regular expressions of other origins, each one matching the whole origin. |
| `paths` | every path | The paths that answer CORS, where `*` is any text, as `/api/*`. |
| `methods` | `*` | The methods that other sites may use. `*` is the one that the browser asks for. |
| `allowed_headers` | `*` | The headers that other sites may send. `*` is the ones that the browser asks for. |
| `exposed_headers` | none | The headers of the answers that their JavaScript may read, as `X-Total`. |
| `max_age` | none | How long a browser keeps the answer of a preflight, as `10.minutes()`. |
| `credentials` | `false` | Let the requests carry cookies. |

A header of CORS that your answer already has, as one written with `ctx.response.header()`,
stays as it is.

## Security Headers

Every answer of your application, an error too, has headers that tell the browser to be
careful with it. They live in `http.helmet`, the struct `HttpHelmet`:

| Header | Value | What it does |
| --- | --- | --- |
| `Content-Security-Policy` | `Csp::new()` | Where the page may load scripts, styles, images and the rest from. See [Content Security Policy](#content-security-policy). |
| `Cross-Origin-Embedder-Policy` | not sent | What a page may load from other sites. |
| `Cross-Origin-Opener-Policy` | `same-origin` | Which windows that the page opens share its process. |
| `Cross-Origin-Resource-Policy` | `same-origin` | Which sites may load the answer. |
| `Origin-Agent-Cluster` | `?1` | Keep the page in a process of its origin. |
| `Referrer-Policy` | `no-referrer` | What the browser says of the page when it leaves it. |
| `Strict-Transport-Security` | `max-age=31536000; includeSubDomains` | Use only `https` for the site and its subdomains, for a year. |
| `X-Content-Type-Options` | `nosniff` | Trust the `Content-Type` of the answer. |
| `X-DNS-Prefetch-Control` | `off` | Do not resolve the links of the page before a click. |
| `X-Download-Options` | `noopen` | Old browsers do not open a download in the site. |
| `X-Frame-Options` | `SAMEORIGIN` | Only the pages of the site may show it in a frame. |
| `X-Permitted-Cross-Domain-Policies` | `none` | No file of policies for old plugins. |
| `X-XSS-Protection` | `0` | Turn off the old filter of browsers, which made pages unsafe. |

### Pages and JSON

Most of these headers only protect a page that the browser opens, so they would only make the
answers of an API bigger and slower. Athenna looks at the `Content-Type` of each answer:

| Answer | Headers |
| --- | --- |
| JSON, as `application/json` and `application/problem+json` | `Cross-Origin-Resource-Policy`, `Strict-Transport-Security` and `X-Content-Type-Options` |
| Any other, as HTML, a text, an image, a redirect or an empty answer | All of them |

What you write in `.helmet()` of a route, of a group or of an answer is always sent, with a
JSON too. To send every header with every answer, as some security scanners ask, set
`http.helmet.all_answers` to `true`:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
pub fn http() -> HttpConfig {
    let mut http = HttpConfig::default();

    http.helmet.all_answers = true;

    http
}
# fn main() {}
```

You may check the headers in your tests:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/", async |ctx: Context| ctx.response.html("<p>Orders</p>"));
Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));

let request = TestRequest::new();

request.get("/").await.assert_header_contains(json!({
    "x-frame-options": "SAMEORIGIN",
    "x-content-type-options": "nosniff",
}));

request
    .get("/orders")
    .await
    .assert_header_contains(json!({ "x-content-type-options": "nosniff" }))
    .assert_header_not_contains_key("x-frame-options");
# }
```

### Changing the Headers

Each header is a field of `http.helmet`, with its name in `snake_case`. A text changes it,
and `None` turns it off:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.helmet.x_frame_options", "DENY")?;
Config::set("http.helmet.cross_origin_embedder_policy", "require-corp")?;
Config::set("http.helmet.strict_transport_security", None::<String>)?;
# Ok(())
# }
```

A header that your answer wrote itself, as with `ctx.response.header()`, always wins over
the ones of `http.helmet`.

### Headers of a Route or a Group

A page may need other headers than the rest of your application, as a widget that other
sites show in a frame. You may change them for a route with `.helmet()`, and what the
`Helmet` does not change still comes from `http.helmet`:

```rust
# use athenna::prelude::*;
Route::get("/widget", async |ctx: Context| ctx.response.html("<p>Orders</p>")).helmet(
    Helmet::new()
        .x_frame_options(None)
        .content_security_policy(Csp::new().frame_ancestors(["https://*.example.com"])),
);
```

A group and a resource have `.helmet()` too, for each of their routes. A route, or an inner
group, that changes the same header keeps its own, as the change closest to the route wins:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::group(|| {
    Route::get("/embed/orders", async |ctx: Context| ctx.response.send(json!([])))
        .helmet(Helmet::new().x_frame_options("DENY"));
    Route::get("/embed/users", async |ctx: Context| ctx.response.send(json!([])));
})
.helmet(Helmet::new().x_frame_options(None).referrer_policy("same-origin"));

let request = TestRequest::new();

request
    .get("/embed/orders")
    .await
    .assert_header_contains(json!({ "x-frame-options": "DENY", "referrer-policy": "same-origin" }));
request
    .get("/embed/users")
    .await
    .assert_header_not_contains_key("x-frame-options")
    .assert_header_contains(json!({ "referrer-policy": "same-origin" }));
# }
```

| Method | Description |
| --- | --- |
| `Helmet::new()` | Changes nothing yet: each method after it changes one header. |
| `Helmet::off()` | Sends none of the headers of `http.helmet`. |
| `content_security_policy(csp)` | Another `Csp`, or `None` to send no policy. |
| `enable_csp_nonces(bool)` | Put a [nonce](#nonces) in the policy of each answer. |
| `cross_origin_embedder_policy(value)` | `Cross-Origin-Embedder-Policy`. |
| `cross_origin_opener_policy(value)` | `Cross-Origin-Opener-Policy`. |
| `cross_origin_resource_policy(value)` | `Cross-Origin-Resource-Policy`. |
| `origin_agent_cluster(value)` | `Origin-Agent-Cluster`. |
| `referrer_policy(value)` | `Referrer-Policy`. |
| `strict_transport_security(value)` | `Strict-Transport-Security`. |
| `x_content_type_options(value)` | `X-Content-Type-Options`. |
| `x_dns_prefetch_control(value)` | `X-DNS-Prefetch-Control`. |
| `x_download_options(value)` | `X-Download-Options`. |
| `x_frame_options(value)` | `X-Frame-Options`. |
| `x_permitted_cross_domain_policies(value)` | `X-Permitted-Cross-Domain-Policies`. |
| `x_xss_protection(value)` | `X-XSS-Protection`. |

The value of a header is a `HelmetValue`: a `&str`, a `String`, or `None` to send no header.

### Headers of One Answer

You may also change the headers of one answer with `ctx.response.helmet()`, over the ones of
its route:

```rust
# use athenna::prelude::*;
async fn embed(ctx: Context) -> Result<Response> {
    ctx.response.helmet(Helmet::new().x_frame_options(None));

    ctx.response.html("<p>Orders</p>")
}
```

So the value of each header comes from the first of these that sets it: the header that the
answer wrote itself, `ctx.response.helmet()`, `.helmet()` of the route, of its groups from
the inner to the outer, and at last `http.helmet`.

### Turning the Headers Off

`Helmet::off()` sends none of the headers of `http.helmet` for a route, a group or a
resource, the policy included. A route of a group with `Helmet::off()` has none of them
either, whatever its own `.helmet()` says:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/legacy", async |ctx: Context| ctx.response.send(json!({}))).helmet(Helmet::off());

TestRequest::new()
    .get("/legacy")
    .await
    .assert_header_not_contains_key("x-frame-options")
    .assert_header_not_contains_key("content-security-policy");
# }
```

To turn them off for the whole application, set `http.helmet.enabled` to `false`.

## Content Security Policy

The `Content-Security-Policy` tells the browser where a page may load its scripts, styles,
images and fonts from, so a script that an attacker writes into the page does not run. The
policy of `http.helmet` is `Csp::new()`, the one of a strict page:

```text
default-src 'self'; base-uri 'self'; font-src 'self' https: data:; form-action 'self'; frame-ancestors 'self'; img-src 'self' data:; object-src 'none'; script-src 'self'; script-src-attr 'none'; style-src 'self' https: 'unsafe-inline'; upgrade-insecure-requests
```

The page, its scripts, its styles, its images and its fonts come from your site, plus styles
and fonts of `https:` and images of `data:`. No `<object>` runs, and no other site may show
the page in a frame.

### Building a Policy

Each method of `Csp` replaces one directive, whole, and `directive()` sets any other one:

```rust
# use athenna::prelude::*;
let csp = Csp::new()
    .script_src(["'self'", "https://cdn.example.com"])
    .connect_src(["'self'", "https://api.example.com"])
    .directive("manifest-src", ["'self'"]);

assert!(csp.to_string().contains("script-src 'self' https://cdn.example.com;"));
```

| Method | Description |
| --- | --- |
| `Csp::new()` | The policy of a strict page, above. |
| `Csp::empty()` | A policy with only the directives given after it. |
| `default_src(values)`, `script_src(values)`, `style_src(values)`, `img_src(values)`, `font_src(values)`, `connect_src(values)`, `frame_src(values)`, `frame_ancestors(values)`, `media_src(values)`, `worker_src(values)`, `form_action(values)` | Replace the values of one directive. |
| `directive(name, values)` | Replace the values of any directive, as `manifest-src`. |
| `report_only()` | Only [report](#reporting-without-blocking) what the policy would block. |
| `value()` | The value of the header, or `None` when the policy has no directive. |

You may give a policy to the whole application in `http.helmet.content_security_policy`, or
to a route with `Helmet::new().content_security_policy()`. `None` sends no policy, and so
does a policy without any directive:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set(
    "http.helmet.content_security_policy",
    Csp::new().img_src(["'self'", "data:", "https://images.example.com"]),
)?;
# Ok(())
# }
```

A `Csp::new()` of a route starts from the policy of a strict page, not from the one of
`http.helmet`, so repeat there the directives of `http.helmet` that the route still needs.

### Reporting Without Blocking

Before you turn on a new policy, you may see what it would block. `report_only()` sends it as
`Content-Security-Policy-Report-Only`, and the browser blocks nothing: it only reports, in
its console, or to the address of a `report-uri` directive:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set(
    "http.helmet.content_security_policy",
    Csp::new().directive("report-uri", ["/csp-reports"]).report_only(),
)?;
# Ok(())
# }
```

### Nonces

A script written inside the page, as `<script>start()</script>`, does not run under the
default policy. A nonce allows it: `ctx.response.csp_nonce()` gives a `CspNonce` with two
random nonces of the answer, `script` and `style`, and the policy of that answer allows them
in `script-src` and `style-src`:

```rust
# use athenna::prelude::*;
async fn home(ctx: Context) -> Result<Response> {
    let nonce = ctx.response.csp_nonce();

    ctx.response.html(format!(r#"<script nonce="{}">start()</script>"#, nonce.script))
}
```

Each answer has nonces of its own, and the same ones however many times you ask for them.
Browsers ignore `'unsafe-inline'` in a directive that has a nonce, so once the policy has
one, every `<style>` written inside the page needs the nonce too.

To put a nonce in the policy of every answer, also of the ones that never ask for it, set
`http.helmet.enable_csp_nonces` to `true`, or give a route
`Helmet::new().enable_csp_nonces(true)`.

### Nonces in Views

A view does not receive the nonces by itself. Write them in the template:

```html
<!-- resources/views/home.edge -->
<script nonce="{{ nonce.script }}">start()</script>
```

And give them to the view in its data, as a `CspNonce` is serializable:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
# View::create_template("home", r#"<script nonce="{{ nonce.script }}">start()</script>"#);
Route::get("/", async |ctx: Context| {
    let nonce = ctx.response.csp_nonce();

    ctx.response.view("home", json!({ "nonce": nonce })).await
});

let response = TestRequest::new().get("/").await;
let html = response.text();
let nonce = html.split('"').nth(1).unwrap_or_default();

assert_eq!(nonce.len(), 32);
assert!(response
    .header("content-security-policy")
    .is_some_and(|csp| csp.contains(&format!("'nonce-{nonce}'"))));
# }
```
