# http

> Receive requests: routes, controllers, middlewares, interceptors and terminators.

- Crate: `athenna-http`
- Candidates in Rust: hyper, hyper-util, and tower-http for the static files
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [validator](validator.md), [crypt](crypt.md)
- Optional: [artisan](artisan.md), [view](view.md), [storage](storage.md), [cache](cache.md)

## Decisions

Approved on 2026-12-28.

- hyper and hyper-util run underneath, with a router of Athenna (changed on 2026-12-28, in part 1). A project never writes one of their types. axum was left out: its server has no limit for the number of headers, no time limit to read them and no time limit to stop, and its router (matchit) cannot answer `/` with `/*`, nor have `/users/:id` and `/users/*` together. The router of Athenna puts a fixed part before a parameter and a parameter before `*`, and goes back when a way ends without a route; `/*` also answers `/`; the last `/` matters; a parameter may be empty; each part of the path is decoded alone, so `%2F` stays in its parameter; `%zz` answers 400; a parameter longer than `http.max_param_length` (100) answers 414; and two routes of the same method and shape are a mistake, even with other names for their parameters.
- `GET` routes answer `HEAD` too, without a body. A route that does not exist answers 404 for any method.
- `Route::register()` gives every mistake of the routes at once, with the code `E_ROUTE_DEFINITION`. `Server::listen()` and the requests of the tests call it.
- Each request runs its method in a task of its own: a panic answers 500 through the handler of errors, and a client that goes away does not stop the method in the middle.
- The route is found before the body is read, so a request to a route that does not exist reads no body.
- `Server::close()` takes no new connection and waits for the open ones and for the terminators and the logs of their requests, all within `http.shutdown_timeout`, then closes them. A method still running goes on in its task until it returns: the time of a method is a limit of part 4.
- The routes live in a routes file, with their groups, prefixes, middlewares, interceptors and limits, not in attributes of the controllers (decided on 2026-12-26). One file shows what protects each route, and a group covers many controllers at once.
- A route points to a method: `Route::get("/orders/:id", OrderController::show)`, so the compiler checks the controller and the method. Paths use `:name` and `*`.
- A group has a prefix, middlewares, interceptors and terminators, but no name: each route takes its whole name, as `.name("admin.orders")` (decided on 2026-12-28).
- A controller is a struct with `#[controller]`, a service of the container that is new in each request (`#[controller(singleton)]` shares one), with injected services. `#[controller]` also goes on its `impl`, so `Route::resource::<OrderController>("orders")` finds `index`, `store`, `show`, `update` and `delete`, and to read the `///` of each method.
- Every controller method, middleware, interceptor, terminator and error handler receives the context: `ctx: Context`, with `ctx.request`, `ctx.response` and `ctx.data`. Copying it is cheap, and every copy is the same request. It may be destructured: `Context { request, response, .. }: Context`.
- A method returns `Result<Response>`, and `ctx.response.status(201).send(order)` gives it. An error returned by a method becomes the response. `send(())` answers an empty body, as for a 204, and a method that returns `Ok(ctx.response)` without `send()` answers its status with an empty body. The first answer stays: after it, `send()` and `status()` change nothing. `header()` works until the answer leaves for the client, so a middleware writes one after `ctx.next()` and an interceptor too, but a terminator comes too late (decided on 2026-12-28). Bytes go with `send_bytes(bytes, content_type)`, as `send()` writes them as a JSON list.
- `ctx.data` is read and written by key: `ctx.data.set("user", user)` and `ctx.data.get::<User>("user")?`. A value is `Serialize`, so the log of the request has it as JSON, with the fields of `logging.hidden` hidden.
- `#[derive(RouteSchema)]` describes a whole route: the fields `params`, `query`, `body` and `headers`, each one a `#[derive(Validate)]` type, and `#[response(201, body = Order)]` for each answer. A method that takes `ctx: Context<StoreOrder>` reads `ctx.request.params().id` and `ctx.request.body()` already typed. The parts are validated after the middlewares and before the method, and every problem of every part comes in one 422, at most 100, in the order body, headers, params and query. Each problem says its part in `in`. Once a part is validated, `input()`, `param()`, `query()`, `header()`, `only()`, `except()` and `filters()` read the validated one too (decided on 2026-12-28): the body and the query keep only the fields of their types, and the parameters and the headers keep the others too. A rule that cannot run, as when the database is down, is the answer as it is. A route without a schema takes `ctx: Context` and reads its parts as JSON and text.
- The type of an answer goes after `body =` (decided on 2026-12-28): two `#[response(400, Problem)]` and `#[response(404, Problem)]` would be a `clippy::duplicated_attributes` in the project. Two answers with the same `description = ".."` still are one, so each answer says its own. A status is a number, a range as `"4xx"`, or `default`, and `description = ".."` says what the answer means.
- `send()` passes the body through the schema of the type of its status (decided on 2026-12-28): the schema of the status, then of its range, then `default`. A field that the type does not have stays out, a flattened map keeps the others, and a body that does not fit, as one without a field the type requires, or with `deny_unknown_fields`, is sent as it is. It covers every `send()` of the route, of a middleware and of the handler of errors too, so `#[response("4xx", body = Problem)]` also passes a 422 through `Problem`. HTML, bytes and files pass untouched, and the interceptors run after it.
- The OpenAPI document is 3.1 (decided on 2026-12-28), as its schemas are the JSON Schema 2020-12 of `validator`. It comes from the `RouteSchema` of each method and from its `///` (decided on 2026-12-26, with the schema approved on 2026-12-28): the first paragraph is the summary and the rest is the description, and a closure uses `.summary()` and `.description()`. `.tags()` and `.security(name)` go on routes, groups and resources (decided on 2026-12-28); `.deprecated()` and `.hide()` on routes. The `operationId` is the name of the route, with `.get` or `.post` when it has more than one method. A route that validates a part has a 422, an answer of error without a type has the body of an error, and a route without answers has a 200.
- The section `openapi` keeps what is global: the title, the version and the description, which come from `app` without it, the servers, the tags, the security schemes and the security of every route. `http.swagger` turns Swagger UI on (`enabled`, on by default), says its path (`route_prefix`, `/docs`) and sends its `Content-Security-Policy` (`static_csp`).
- With the feature `swagger`, the files of Swagger UI 5.32.1 are in the crate, with `LICENSE-SWAGGER-UI.md` (decided on 2026-12-28). `/docs` answers the page, `/docs/json` the document, `/docs/yaml` the document in YAML with the feature `yaml`, and `/docs/static/` the files. A route of the project at one of these paths wins, they are not in `Route::list()`, and the global middlewares run before them. The page has no script of its own inside it, so its policy needs no hash.
- `.consumes()`, `.produces()` and `.externalDocs()` of a route, the scopes of `.security()`, and `.body()`, `.param()`, `.queryString()` and `.response()` of a route were removed (decided on 2026-12-28): no project used them, and the `RouteSchema` takes the place of the last four.
- A middleware is a struct with `#[middleware(name = "auth")]`, or `#[middleware(global)]`, and `impl Middleware`. A middleware with a parameter is a function that returns a closure, `move |ctx: Context| async move { .. }`, used as `.middleware(can("orders:write"))`. A route uses a named one by its name. A middleware that answers without an error, as a redirect, sends the response and the request stops there. `#[interceptor]` and `#[terminator]` work the same way. Without `name`, the name is the one of the struct in camel case, as `authMiddleware`. Two with the same name are a mistake of `Route::register()`, and so is a name that does not exist. A global one runs in every request, so a route does not name it.
- The order is the one of Laravel for Rust (decided on 2026-12-28): `Server::middleware()` in the order given, the global structs by their name, the outer group, the inner group, then the route, each in the order of its calls. Interceptors and terminators follow the same order.
- A middleware may run around the rest of the request with `ctx.next().await` (decided on 2026-12-28): the middlewares after it, the method and the handler of errors run in the same task, so a scope opened around it, as one of `tokio::task_local!`, covers them. The interceptors and the terminators run after it, out of the scope. The code after it sees the status and the body, before the interceptors. As in Laravel for Rust, an error or a panic of the rest is already the error answer when it comes back, and an error that the middleware returns after it takes the place of that answer. The answer it sees is given, so `status()` and `send()` change nothing after it, but `header()` still writes, as a `Server-Timing` with the time of the method. A middleware that does not call it runs before the method, and `next()` runs the rest only once.
- A request runs so: the route and the body; the data of `.data(key, value)`; the middlewares; the method; the interceptors; the answer; then, when its body was sent or the client went away, the terminators and the log. A request without a route runs the global middlewares, then the 404. An error before the middlewares, as a body too big, skips them, and the interceptors, the terminators and the log still run. A URL that cannot be read (400) or a parameter too long (414) has no route, so only the global ones run after the method.
- An error answer keeps the headers written before it, as one of a middleware, except the ones of the old body: `Content-Type`, `Content-Length`, `Content-Disposition`, `Content-Encoding`, `Content-Range`, `ETag` and `Last-Modified`.
- Interceptors change an answer with a value: JSON, a text or HTML. An empty answer, bytes and a file pass untouched. A text that an interceptor gives keeps its type of content, and any other value becomes JSON. An interceptor that fails gives its error to the handler of errors, and the interceptors run once more on the error answer; a second failure keeps the error answer as it is.
- Terminators run after the answer, in a task of their own, so the client does not wait for them. They see the status and `response_time()`, which stops when the body was sent. A terminator that fails goes to the log of errors and changes nothing. They run even when the client went away, so the log has every request.
- The log of each request goes to the channel of `http.logger.channel` (`request`), with its method, URL, status, time, parameters, query, headers, body, the headers and the body of the answer, and `ctx.data`. `LOG_HTTP=false` turns it off, and `http.logger.ignore_paths` leaves paths out. The bodies of bytes and files are not written.
- A span `request` with `id`, `method`, `path` and `route` covers the whole request, its tasks and its terminators, so each log of `Log::` inside it has them.
- `ctx.request.filters()` reads `page`, `limit`, `search`, `select`, `includes`, `where` and `orderby` of the query, and its methods say what the client may send. Something not allowed is a 422 `E_INVALID_FILTER`, or is dropped with `.on_denied(OnDenied::Ignore)`. It ends with `.await` or `.sync()`.
- The body is read up to its limit before the middlewares, so a middleware may check a signature with `ctx.request.raw_body()`. A route that reads a big body in pieces, as a proxy, says `.stream_body()`.
- The exceptions of HTTP, as `NotFoundException::new("..")`, are `Exception` values with their status and code.
- Tests send requests to the application in the same process, with `TestRequest`, which keeps the cookies as a browser and is same-origin.
- Cookies are encrypted with a key derived from `APP_KEY`, and the old keys of `APP_PREVIOUS_KEYS` still read them. `Cookie::new(..).plain()` makes one that the JavaScript of the browser reads.
- Sessions and CSRF are named middlewares, `"session"` and `"csrf"`, on the routes that need them. The stores of sessions are `cookie` (the default), `memory`, `file` and `cache`; `database` comes with that package. CSRF passes `GET`, `HEAD`, `OPTIONS` and requests with `Sec-Fetch-Site: same-origin`, and the others need the token.
- Signed URLs use the name of the route: `Route::signed_url("unsubscribe", params)` and `Route::temporary_signed_url(..)`, checked by the middleware `"signed"`. The signature covers the path and the query, not the host, so a proxy with `https` does not break it. `Route::url(name, params)` builds a URL without a signature.
- `logger.ignore_paths` takes patterns: `["*"]` ignores every request and `"/public/*"` a folder.
- There is no AWS Lambda support.

## Security

- `Exception::to_json()` always has the message and the other information. The error handler removes the other information, and the message of a failure of the server, outside debug mode.
- Limits are on by default: a body of 1 MB and 30 seconds for the method, and a route changes them with `.body_limit()` and `.timeout()`. A stream or server-sent events are not cut, because the time counts only until the method returns. Headers have a limit too.
- `X-Forwarded-For` is only read when the project says which proxy it trusts.
- An error with status 500 or more hides its message and details outside debug mode, as a failure of the server. The errors of HTTP, as `ServiceUnavailableException::new("Back in a minute.")`, are written for the client, so they show their message (decided on 2026-12-28). The errors that Athenna creates for itself, as a panic, are hidden.
- CORS is closed by default. The configuration of the template opens it.
- The keys of cookies and signed URLs are derived from `APP_KEY` with purposes of their own. Their texts of HKDF never start with `athenna:crypt:`, so they never share a key with `Crypt::purpose()` of the project.

## Performance and memory

- The hooks and the interceptors share one context, and the body becomes JSON once.
- Copying the context copies a pointer.

## Parts

1. Routes, controllers, the context, `Request`, `Response`, errors, `Server` and `TestRequest`.
2. Middlewares, interceptors, terminators, `ctx.data`, the log of each request and its span.
3. `RouteSchema`, the OpenAPI document and Swagger UI.
4. CORS, helmet, rate limit, static files, uploads, limits (with a time to read the body and the time of a method), trusted proxies and the id of each request.
5. Cookies, sessions, CSRF and signed URLs.
6. `route:list` (with the middlewares, interceptors and terminators of each route in `RouteJson`), the guide, the docs and the inventory.

## Promised by other packages

- `logger` (2026-12-24): a span `request` for each request, with `id`, `method`, `path` and `route`, and the `RequestLog` of each request for the `request` formatter. Its headers and bodies go as JSON values, already parsed, so `logging.hidden` finds their fields. A body kept as one text is only hidden where it has `name=value`. Part 2.
- `test` (2026-12-24): sending a request to the application in a test, and the asserts of its response, behind the feature `testing`, which `athenna-test` turns on. Part 1.
- `validator` (2026-12-26): `ValidationError` as the response 422, and the schemas of `JsonSchema`. Done in part 3.
- `view` (2026-12-26): `ctx.response.view(name, data)` renders with `View::render`. Part 1.
- `storage`: `UploadedFile::store()` (part 4), answers that download a file (part 1) and the signed URLs of `fs` (part 5).
- `crypt` (2026-12-24): the keys of cookies, sessions and signed URLs. Part 5.
- The rate limit counts in the memory of the process, and in the store of `cache` with its feature. Part 4.
