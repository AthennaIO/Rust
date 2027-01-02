//! The routes of the application.

pub(crate) mod path;

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use athenna_common::{Exception, Result, Str, Value};
use http::Method;
use serde::Serialize;
use smallvec::SmallVec;

use crate::answers::Answers;
use crate::context::Context;
use crate::handler::{Endpoint, Erased, Handler, ResourceController, erase};
use crate::helmet::Helmet;
use crate::middleware::{
    AnyInterceptor, AnyMiddleware, AnyTerminator, IntoInterceptor, IntoMiddleware, IntoTerminator,
    Kind, Known, Use,
};
use crate::rate_limit::RateLimit;
use crate::request::Params;
use path::{Found, Miss, Pattern, Tree};

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    routes: Vec::new(),
    groups: Vec::new(),
    version: 0,
});

/// The routes, ready to answer, with the version of the registry and the path of Swagger
/// UI they came from.
static TABLE: Mutex<Option<Cached>> = Mutex::new(None);

type Cached = (u64, Option<String>, Arc<Table>);

thread_local! {
    /// The groups whose closure is running. The closure runs on the thread that called
    /// `Route::group()`, so the routes it creates are always theirs.
    static OPEN: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

struct Registry {
    routes: Vec<Definition>,
    /// The routes of each group, with the ones of the groups inside it.
    groups: Vec<Vec<usize>>,
    /// Changes with each route, so the table is built again.
    version: u64,
}

struct Definition {
    path: String,
    methods: Vec<Method>,
    handler: Erased,
    name: Option<String>,
    /// In the order they were given: the one of the route, then the groups, from the
    /// inside out.
    prefixes: Vec<String>,
    deleted: bool,
    /// In the order they run: the outer group, the inner group, then the route.
    middlewares: Vec<Use<dyn AnyMiddleware>>,
    interceptors: Vec<Use<dyn AnyInterceptor>>,
    terminators: Vec<Use<dyn AnyTerminator>>,
    /// How many of each list every group put at its start, so the next one of the same
    /// group goes after them.
    by_group: HashMap<(usize, Kind), usize>,
    data: Vec<Shared>,
    /// What the OpenAPI document says of the route.
    doc: RouteDoc,
    /// The limits of the route, when it has its own.
    limits: Limits,
    /// The headers of security of the route, over the ones of `http.helmet`.
    helmet: Option<Helmet>,
    /// The rate limits of the route and its groups, among its middlewares.
    rate_limits: Vec<Arc<RateLimit>>,
    /// `RateLimit::none()`: no rate limit of an outer group, nor of `http.rate_limit`.
    rate_limit_none: bool,
    /// `Route::fallback()`: it answers the paths under its prefixes that nothing else has.
    fallback: bool,
    /// The route of a WebSocket, which `route:list` shows as `WS`.
    socket: bool,
    /// If the prefixes of the groups stay out of its path, as the browser does not know them.
    rooted: bool,
}

/// The limits of a route, when it changes the ones of `http`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Limits {
    /// The biggest body read into memory, in bytes.
    pub(crate) body: Option<usize>,
    /// The biggest body of a form with files, in bytes.
    pub(crate) upload: Option<usize>,
    /// How long the middlewares and the method may take. `Some(None)` is no limit.
    pub(crate) timeout: Option<Option<Duration>>,
    /// The method reads the body in pieces, with `ctx.request.stream()`.
    pub(crate) stream: bool,
}

impl Limits {
    /// Take the limits of a group that the route does not have, as the one closest to the
    /// route wins.
    fn inherit(&mut self, group: Limits) {
        self.body = self.body.or(group.body);
        self.upload = self.upload.or(group.upload);
        self.timeout = self.timeout.or(group.timeout);
    }
}

/// What the OpenAPI document says of a route, besides its schema.
#[derive(Debug, Clone, Default)]
pub(crate) struct RouteDoc {
    pub(crate) summary: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) security: Vec<String>,
    pub(crate) deprecated: bool,
    pub(crate) hidden: bool,
}

impl RouteDoc {
    fn tag(&mut self, tag: String) {
        if !self.tags.contains(&tag) {
            self.tags.push(tag);
        }
    }

    fn secure(&mut self, name: String) {
        if !self.security.contains(&name) {
            self.security.push(name);
        }
    }
}

/// A value of `Route::data()`, the same in every request.
pub(crate) type Shared = (String, Arc<dyn Any + Send + Sync>, Value);

impl Definition {
    fn new(path: String, methods: Vec<Method>, handler: Erased, name: Option<String>) -> Self {
        Self {
            path,
            methods,
            handler,
            name,
            prefixes: Vec::new(),
            deleted: false,
            middlewares: Vec::new(),
            interceptors: Vec::new(),
            terminators: Vec::new(),
            by_group: HashMap::new(),
            data: Vec::new(),
            doc: RouteDoc::default(),
            limits: Limits::default(),
            helmet: None,
            rate_limits: Vec::new(),
            rate_limit_none: false,
            fallback: false,
            socket: false,
            rooted: false,
        }
    }

    /// The methods, for `route:list`.
    fn shown_methods(&self) -> Vec<String> {
        if self.socket {
            return vec!["WS".to_string()];
        }

        self.methods.iter().map(ToString::to_string).collect()
    }

    /// Tell if the route leaves the limit of `http.rate_limit`: it has its own, or none.
    fn rate_limited(&self) -> bool {
        self.rate_limit_none || !self.rate_limits.is_empty()
    }

    /// Give the route a rate limit of its own, at the end of its middlewares, or take its
    /// own ones out with `RateLimit::none()`.
    fn own_rate_limit(&mut self, limit: RateLimit) {
        if limit.none {
            let own = std::mem::take(&mut self.rate_limits);

            self.middlewares.retain(|used| match used {
                Use::Value(value) => !own
                    .iter()
                    .any(|limit| std::ptr::addr_eq(Arc::as_ptr(limit), Arc::as_ptr(value))),
                Use::Named(_) => true,
            });
            self.rate_limit_none = true;

            return;
        }

        let limit = Arc::new(limit);

        self.middlewares
            .push(Use::Value(Arc::clone(&limit) as Arc<dyn AnyMiddleware>));
        self.rate_limits.push(limit);
        self.rate_limit_none = false;
    }

    /// The limits of the route, in the order of its middlewares: of the outer groups
    /// first.
    fn rate_limits_in_order(&self) -> Vec<Arc<RateLimit>> {
        self.middlewares
            .iter()
            .filter_map(|used| match used {
                Use::Value(value) => self
                    .rate_limits
                    .iter()
                    .find(|limit| std::ptr::addr_eq(Arc::as_ptr(limit), Arc::as_ptr(value)))
                    .cloned(),
                Use::Named(_) => None,
            })
            .collect()
    }

    /// Put one at the start of a list, after the ones the same group put before.
    fn insert_for_group(
        &mut self,
        group: usize,
        kind: Kind,
        insert: impl FnOnce(&mut Self, usize),
    ) {
        let position = self.by_group.get(&(group, kind)).copied().unwrap_or(0);

        insert(self, position);
        self.by_group.insert((group, kind), position + 1);
    }

    fn url(&self) -> String {
        if self.rooted {
            return path::join(&[], &self.path);
        }

        let prefixes: Vec<String> = self.prefixes.iter().rev().cloned().collect();

        path::join(&prefixes, &self.path)
    }

    /// The URL that the lists show: a fallback is `{fallback}` under its prefix, as
    /// `/admin/{fallback}`.
    fn shown_url(&self) -> String {
        match self.fallback {
            true => {
                let prefixes: Vec<String> = self.prefixes.iter().rev().cloned().collect();

                path::join(&prefixes, "{fallback}")
            }
            false => self.url(),
        }
    }
}

impl Registry {
    /// The routes changed, so the table is built again.
    fn changed(&mut self) {
        self.version += 1;
        // While the registry is locked, so who reads the new number waits for the change.
        VERSION.fetch_add(1, Ordering::AcqRel);
    }
}

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A route, created by `Route::get()` and the other functions of `Route`. Its functions,
/// as `.name()`, change it.
///
/// The routes live in one file of the application, with their groups and prefixes.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[controller]
/// pub struct OrderController;
///
/// impl OrderController {
///     pub async fn show(&self, ctx: Context) -> Result<Response> {
///         ctx.response.send(json!({ "id": ctx.request.param::<u64>("id")? }))
///     }
/// }
///
/// Route::get("/orders/:id", OrderController::show).name("orders.show");
/// Route::post("/webhooks", async |ctx: Context| ctx.response.status(204).send(()));
///
/// Route::group(|| {
///     Route::get("/orders/:id", OrderController::show);
/// })
/// .prefix("/v1");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    id: usize,
}

impl Route {
    /// Answer `GET` and `HEAD` at a path. A path has `:name` for a parameter and `*` for the
    /// rest of it, as `/orders/:id` or `/files/*`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    /// ```
    pub fn get<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::GET, Method::HEAD], handler)
    }

    /// Answer `HEAD` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::head("/ping", async |ctx: Context| ctx.response.status(204).send(()));
    /// ```
    pub fn head<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::HEAD], handler)
    }

    /// Answer `POST` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(ctx.request.body()));
    /// ```
    pub fn post<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::POST], handler)
    }

    /// Answer `PUT` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::put("/orders/:id", async |ctx: Context| ctx.response.send(ctx.request.body()));
    /// ```
    pub fn put<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::PUT], handler)
    }

    /// Answer `PATCH` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::patch("/orders/:id", async |ctx: Context| ctx.response.send(ctx.request.body()));
    /// ```
    pub fn patch<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::PATCH], handler)
    }

    /// Answer `DELETE` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::delete("/orders/:id", async |ctx: Context| ctx.response.status(204).send(()));
    /// ```
    pub fn delete<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::DELETE], handler)
    }

    /// Answer `OPTIONS` at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::options("/orders", async |ctx: Context| {
    ///     ctx.response.header("Allow", "GET, POST").status(204).send(())
    /// });
    /// ```
    pub fn options<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        Self::route(path, [Method::OPTIONS], handler)
    }

    /// Answer every method at a path: `GET`, `HEAD`, `POST`, `PUT`, `PATCH`, `DELETE` and
    /// `OPTIONS`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::any("/echo", async |ctx: Context| ctx.response.send(json!({ "method": ctx.request.method() })));
    /// ```
    pub fn any<M: 'static>(path: &str, handler: impl Handler<M>) -> Self {
        let methods = [
            Method::HEAD,
            Method::OPTIONS,
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ];

        Self::route(path, methods, handler)
    }

    /// Answer these methods at a path.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::route("/search", [Method::GET, Method::POST], async |ctx: Context| {
    ///     ctx.response.send(json!([]))
    /// });
    /// ```
    #[allow(
        clippy::self_named_constructors,
        reason = "`Route.route()` of the Node.js version"
    )]
    pub fn route<M: 'static>(
        path: &str,
        methods: impl IntoIterator<Item = Method>,
        handler: impl Handler<M>,
    ) -> Self {
        add(Definition::new(
            path.to_string(),
            methods.into_iter().collect(),
            erase(handler),
            None,
        ))
    }

    /// Add the route of a WebSocket, which only answers `GET`.
    pub(crate) fn socket<M: 'static>(path: &str, name: String, handler: impl Handler<M>) -> Self {
        let mut handler = erase(handler);

        handler.name = name;

        let mut definition = Definition::new(path.to_string(), vec![Method::GET], handler, None);

        definition.socket = true;
        definition.doc.hidden = true;

        add(definition)
    }

    /// Keep the path as it is in a group, whose middlewares still run.
    pub(crate) fn rooted(self, handler: String) -> Self {
        change(self.id, |route| {
            route.handler.name = handler;
            route.rooted = true;
            route.doc.hidden = true;
        });
        self
    }

    /// Answer the `GET` and `HEAD` requests that no route and no file of `public/` has,
    /// instead of a 404, as a page of an application of the browser that has its own
    /// routes. In a group, it answers only the paths under the prefix of the group, and
    /// runs its middlewares; the fallback of the longest prefix wins. Another method, as
    /// a `POST` to a missing path, answers 404 without it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::fallback(async |ctx: Context| {
    ///     ctx.response.header("Content-Type", "text/html").send("<div id=\"app\"></div>")
    /// });
    /// ```
    pub fn fallback<M: 'static>(handler: impl Handler<M>) -> Self {
        let mut definition = Definition::new(
            String::new(),
            vec![Method::GET, Method::HEAD],
            erase(handler),
            None,
        );

        definition.fallback = true;
        add(definition)
    }

    /// Answer `GET` and `HEAD` at a path with a redirect to another URL, with this status,
    /// as 301 or 302.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// Route::redirect("/docs", "https://example.com/docs", 301);
    /// ```
    pub fn redirect(path: &str, url: &str, status: u16) -> Self {
        let url = url.to_string();

        Self::get(path, move |ctx: Context| {
            let url = url.clone();

            async move { ctx.response.status(status).redirect_to(&url) }
        })
    }

    /// Answer `GET` and `HEAD` at a path with a template of `resources/views`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::view("/welcome", "welcome", json!({ "name": "Ana" }));
    /// ```
    #[cfg(feature = "view")]
    pub fn view(path: &str, view: &str, data: impl Serialize) -> Self {
        let view = view.to_string();
        let data = serde_json::to_value(data).unwrap_or(Value::Null);

        Self::get(path, move |ctx: Context| {
            let (view, data) = (view.clone(), data.clone());

            async move { ctx.response.view(&view, data).await }
        })
    }

    /// Create the routes of a group: its functions, as `.prefix()`, change each of them,
    /// with the ones of the groups inside it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///
    ///     Route::group(|| {
    ///         Route::get("/report", async |ctx: Context| ctx.response.send(json!({})));
    ///     })
    ///     .prefix("/admin");
    /// })
    /// .prefix("/v1"); // GET /v1/orders and GET /v1/admin/report
    /// ```
    pub fn group(routes: impl FnOnce()) -> RouteGroup {
        /// Closes the group even when its closure panics.
        struct Opened;

        impl Drop for Opened {
            fn drop(&mut self) {
                OPEN.with_borrow_mut(|open| open.pop());
            }
        }

        let id = {
            let mut registry = registry();

            registry.groups.push(Vec::new());
            registry.groups.len() - 1
        };

        OPEN.with_borrow_mut(|open| open.push(id));

        let opened = Opened;

        routes();
        drop(opened);

        RouteGroup { id }
    }

    /// Create the routes of a resource, with the methods of its controller that exist:
    ///
    /// | Method | Path | Action |
    /// | --- | --- | --- |
    /// | `GET` | `/orders` | `index` |
    /// | `POST` | `/orders` | `store` |
    /// | `GET` | `/orders/:id` | `show` |
    /// | `PUT` | `/orders/:id` | `update` |
    /// | `DELETE` | `/orders/:id` | `delete` |
    ///
    /// A dot nests a resource, as `users.posts` for `/users/:user_id/posts`. The `impl` of
    /// the controller has `#[controller]`, so its methods are found.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    ///
    ///     pub async fn show(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!({ "id": ctx.request.param::<u64>("id")? }))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders"); // GET /orders and GET /orders/:id
    /// ```
    pub fn resource<C: ResourceController>(path: &str) -> RouteResource {
        let path = path.trim_matches('/');
        let mut tokens: Vec<&str> = path.split('.').collect();
        let main = tokens.pop().unwrap_or_default();
        let parents: Vec<String> = tokens
            .iter()
            .map(|token| {
                format!(
                    "{token}/:{}_id",
                    Str::to_snake_case(&Str::singularize(token))
                )
            })
            .collect();
        let base = match parents.is_empty() {
            true => format!("/{main}"),
            false => format!("/{}/{main}", parents.join("/")),
        };
        let routes = C::actions()
            .into_iter()
            .map(|action| {
                let (methods, path) = match action.kind {
                    RouteResourceType::Index => (vec![Method::GET, Method::HEAD], base.clone()),
                    RouteResourceType::Store => (vec![Method::POST], base.clone()),
                    RouteResourceType::Show => {
                        (vec![Method::GET, Method::HEAD], format!("{base}/:id"))
                    }
                    RouteResourceType::Update => (vec![Method::PUT], format!("{base}/:id")),
                    RouteResourceType::Delete => (vec![Method::DELETE], format!("{base}/:id")),
                };
                let mut handler = action.handler;

                handler.name = action.name.to_string();

                let route = add(Definition::new(
                    path,
                    methods,
                    handler,
                    Some(action.name.replace("::", ".")),
                ));

                (action.kind, route)
            })
            .collect();

        RouteResource { routes }
    }

    /// The URL of the route with the name, as `https://example.com/users/7?tab=posts`: the
    /// parameters with the names of its path fill it, `*` the rest of a path, and the
    /// others go to the query, encoded, with brackets for lists and objects. In a request,
    /// the protocol and the host are its own, and `APP_URL` outside, as in a command.
    ///
    /// # Errors
    ///
    /// When no route has the name, or a parameter of its path is missing.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Config::set("app.url", "https://example.com")?;
    /// Route::get("/users/:id", async |ctx: Context| ctx.response.send(())).name("users.show");
    ///
    /// let url = Route::url("users.show", json!({ "id": 7, "tab": "posts" }))?;
    ///
    /// assert_eq!(url, "https://example.com/users/7?tab=posts");
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn url(name: &str, params: impl Serialize) -> Result<String> {
        crate::urls::route(name, params)
    }

    /// The URL of [`Route::url()`] with a signature of `APP_KEY`, so the middleware
    /// `signed_url` refuses it when anything changed, as an unsubscribe link of a mail. The
    /// signature covers the path and the query, not the host, so a proxy with `https`
    /// does not break it, nor the body.
    ///
    /// # Errors
    ///
    /// The ones of [`Route::url()`], a parameter named `signature`, `expires` or `once`, which
    /// the URL keeps for itself, and a missing `APP_KEY`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// Config::set("app.url", "https://example.com")?;
    /// Route::get("/unsubscribe/:user", async |ctx: Context| ctx.response.send(()))
    ///     .name("unsubscribe")
    ///     .middleware("signed_url");
    ///
    /// let url = Route::signed_url("unsubscribe", json!({ "user": 7 }))?;
    ///
    /// assert!(url.starts_with("https://example.com/unsubscribe/7?signature="));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn signed_url(name: &str, params: impl Serialize) -> Result<String> {
        crate::urls::signed(name, params, None)
    }

    /// The URL of [`Route::signed_url()`] that expires after a time, as a link to download
    /// an invoice.
    ///
    /// # Errors
    ///
    /// The ones of [`Route::signed_url()`].
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// Route::get("/invoices/:id", async |ctx: Context| ctx.response.send(()))
    ///     .name("invoices.download")
    ///     .middleware("signed_url");
    ///
    /// let url = Route::temporary_signed_url("invoices.download", 30.minutes(), json!({ "id": 42 }))?;
    ///
    /// assert!(url.contains("?expires="));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    pub fn temporary_signed_url(
        name: &str,
        expires_in: Duration,
        params: impl Serialize,
    ) -> Result<String> {
        crate::urls::signed(name, params, Some(expires_in))
    }

    /// The URL of [`Route::temporary_signed_url()`] that opens only once, as a link to sign
    /// in, or the URL of a WebSocket. The middleware `signed_url` writes in the default store of
    /// `cache` that it was used, and refuses the next request with a 403
    /// `E_USED_SIGNATURE`.
    ///
    /// With more than one server, the default store must be one that they share, as
    /// `redis`.
    ///
    /// # Errors
    ///
    /// The ones of [`Route::signed_url()`].
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_config::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// # Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// Route::get("/sign-in/:user", async |ctx: Context| ctx.response.send(()))
    ///     .name("sign-in")
    ///     .middleware("signed_url");
    ///
    /// let url = Route::single_use_signed_url("sign-in", 15.minutes(), json!({ "user": 7 }))?;
    ///
    /// assert!(url.contains("?once="));
    /// # Ok::<(), athenna_common::Exception>(())
    /// ```
    #[cfg(feature = "cache")]
    pub fn single_use_signed_url(
        name: &str,
        expires_in: Duration,
        params: impl Serialize,
    ) -> Result<String> {
        crate::urls::single_use(name, params, expires_in)
    }

    /// The routes, with the prefixes of their groups.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).name("orders.index");
    ///
    /// let routes = Route::list();
    ///
    /// assert_eq!(routes[0].url, "/orders");
    /// assert_eq!(routes[0].methods, ["GET", "HEAD"]);
    /// assert_eq!(routes[0].name.as_deref(), Some("orders.index"));
    /// ```
    pub fn list() -> Vec<RouteJson> {
        let globals = crate::middleware::globals();
        let joined = |global: &[String], own: Vec<String>| {
            global.iter().cloned().chain(own).collect::<Vec<_>>()
        };

        registry()
            .routes
            .iter()
            .filter(|route| !route.deleted)
            .map(|route| RouteJson {
                url: route.shown_url(),
                methods: route.shown_methods(),
                name: route.name.clone(),
                handler: route.handler.name.clone(),
                middlewares: MiddlewareRecord {
                    middlewares: joined(
                        &globals.middlewares,
                        route.middlewares.iter().map(Use::shown).collect(),
                    ),
                    interceptors: joined(
                        &globals.interceptors,
                        route.interceptors.iter().map(Use::shown).collect(),
                    ),
                    terminators: joined(
                        &globals.terminators,
                        route.terminators.iter().map(Use::shown).collect(),
                    ),
                },
            })
            .collect()
    }

    /// Check the routes and make them ready to answer. `Server::listen()` and the requests
    /// of the tests call it.
    ///
    /// # Errors
    ///
    /// Every mistake at once, as a path that cannot be read or two routes of the same
    /// method and path, with the code `E_ROUTE_DEFINITION`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/users/:id", async |ctx: Context| ctx.response.send("one"));
    /// Route::get("/users/:slug", async |ctx: Context| ctx.response.send("other"));
    ///
    /// let error = Route::register().unwrap_err();
    ///
    /// assert_eq!(error.code, "E_ROUTE_DEFINITION");
    /// ```
    pub fn register() -> Result<()> {
        table().map(|_| ())
    }

    /// Give the route a name, to find it later.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders/:id", async |ctx: Context| ctx.response.send(json!({}))).name("orders.show");
    /// ```
    pub fn name(self, name: &str) -> Self {
        change(self.id, |route| route.name = Some(name.to_string()));
        self
    }

    /// Put a prefix before the path of the route.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).prefix("/v1"); // GET /v1/orders
    /// ```
    pub fn prefix(self, prefix: &str) -> Self {
        change(self.id, |route| route.prefixes.push(prefix.to_string()));
        self
    }

    /// Run a middleware before the method: the name of a struct with `#[middleware]`, a
    /// value or a closure. They run in the order they are given, after the ones of the
    /// groups.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(json!({})))
    ///     .middleware(async |ctx: Context| {
    ///         if ctx.request.header("x-api-key").is_none() {
    ///             return Err(UnauthorizedException::new("Send a key."));
    ///         }
    ///
    ///         Ok(())
    ///     });
    /// ```
    pub fn middleware<K>(self, middleware: impl IntoMiddleware<K>) -> Self {
        let middleware = middleware.into_use();

        change(self.id, |route| route.middlewares.push(middleware));
        self
    }

    /// Change the body of the answer after the method: the name of a struct with
    /// `#[interceptor]`, a value or a closure.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
    ///     .interceptor(async |ctx: Context| Ok(json!({ "data": ctx.response.body() })));
    /// ```
    pub fn interceptor<K>(self, interceptor: impl IntoInterceptor<K>) -> Self {
        let interceptor = interceptor.into_use();

        change(self.id, |route| route.interceptors.push(interceptor));
        self
    }

    /// Run a terminator after the answer is sent: the name of a struct with
    /// `#[terminator]`, a value or a closure.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_logger::Log;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])))
    ///     .terminator(async |ctx: Context| {
    ///         Log::info(format!("answered {}", ctx.response.status_code()));
    ///
    ///         Ok(())
    ///     });
    /// ```
    pub fn terminator<K>(self, terminator: impl IntoTerminator<K>) -> Self {
        let terminator = terminator.into_use();

        change(self.id, |route| route.terminators.push(terminator));
        self
    }

    /// The summary of the route in the OpenAPI document. A method of a controller has the
    /// first paragraph of its `///`, so this is for a closure, or to say another one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
    ///     .summary("Tell if the server is up");
    /// ```
    pub fn summary(self, summary: &str) -> Self {
        change(self.id, |route| {
            route.doc.summary = Some(summary.to_string())
        });
        self
    }

    /// The description of the route in the OpenAPI document, in Markdown. A method of a
    /// controller has its `///` after the first paragraph.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok"))
    ///     .description("Answers `ok` while the server takes requests.");
    /// ```
    pub fn description(self, description: &str) -> Self {
        change(self.id, |route| {
            route.doc.description = Some(description.to_string())
        });
        self
    }

    /// Put the route under these tags in the OpenAPI document. Swagger UI shows the
    /// routes of each tag together.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).tags(["orders"]);
    /// ```
    pub fn tags<T: Into<String>>(self, tags: impl IntoIterator<Item = T>) -> Self {
        let tags: Vec<String> = tags.into_iter().map(Into::into).collect();

        change(self.id, |route| {
            tags.into_iter().for_each(|tag| route.doc.tag(tag))
        });
        self
    }

    /// Say in the OpenAPI document that the route needs a security scheme of
    /// `openapi.security_schemes`, as `bearer`. With more than one, any of them is enough.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/me", async |ctx: Context| ctx.response.send(json!({}))).security("bearer");
    /// ```
    pub fn security(self, name: &str) -> Self {
        change(self.id, |route| route.doc.secure(name.to_string()));
        self
    }

    /// Mark the route as deprecated in the OpenAPI document. It still answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/v1/orders", async |ctx: Context| ctx.response.send(json!([]))).deprecated();
    /// ```
    pub fn deprecated(self) -> Self {
        change(self.id, |route| route.doc.deprecated = true);
        self
    }

    /// Leave the route out of the OpenAPI document. It still answers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/webhooks/payments", async |ctx: Context| ctx.response.send(())).hide();
    /// ```
    pub fn hide(self) -> Self {
        change(self.id, |route| route.doc.hidden = true);
        self
    }

    /// Give the route a value, that each request finds in `ctx.data` before the
    /// middlewares, as the permission a middleware checks.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/orders", async |ctx: Context| {
    ///     let permission = ctx.data.get::<String>("permission")?;
    ///
    ///     ctx.response.send(json!({ "permission": *permission }))
    /// })
    /// .data("permission", "orders:write".to_string());
    /// ```
    pub fn data<T: Serialize + Send + Sync + 'static>(self, key: &str, value: T) -> Self {
        let json = serde_json::to_value(&value).unwrap_or(Value::Null);
        let value: Arc<dyn Any + Send + Sync> = Arc::new(value);

        change(self.id, |route| {
            route.data.retain(|(each, _, _)| each != key);
            route.data.push((key.to_string(), value, json));
        });
        self
    }

    /// Change the biggest body of the route, in bytes, as a JSON, a form or a text. A
    /// bigger one answers 413 before the middlewares. Without it, `http.body_limit`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/imports", async |ctx: Context| ctx.response.status(202).send(()))
    ///     .body_limit(10.megabytes());
    /// ```
    pub fn body_limit(self, bytes: usize) -> Self {
        change(self.id, |route| route.limits.body = Some(bytes));
        self
    }

    /// Change the biggest body of a form with files of the route, in bytes. A bigger one
    /// answers 413 before the middlewares. Without it, `http.uploads.limit`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/videos", async |ctx: Context| ctx.response.status(201).send(()))
    ///     .upload_limit(500.megabytes());
    /// ```
    pub fn upload_limit(self, bytes: usize) -> Self {
        change(self.id, |route| route.limits.upload = Some(bytes));
        self
    }

    /// Read the body in the method, in pieces as it arrives, with `ctx.request.stream()`,
    /// instead of before the middlewares, as for a big file that goes to a disk without
    /// staying in memory. `body()` is then empty, and the limit of the body is the one of
    /// the forms with files, `.upload_limit()` or `http.uploads.limit`. The method reads
    /// the body, so the time of `http.timeout` counts it: give a big body `.timeout(None)`,
    /// and `http.body_timeout` still stops one that arrives too slowly.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::put("/backups/:name", async |ctx: Context| {
    ///     let mut body = ctx.request.stream()?;
    ///
    ///     while let Some(chunk) = body.chunk().await? {
    ///         // write the chunk
    ///     }
    ///
    ///     ctx.response.status(204).send(())
    /// })
    /// .stream_body()
    /// .upload_limit(1.gigabytes())
    /// .timeout(None);
    /// ```
    pub fn stream_body(self) -> Self {
        change(self.id, |route| route.limits.stream = true);
        self
    }

    /// Change how long the middlewares and the method of the route may take. A slower
    /// request answers 503, and its method stops. `None` takes the limit away, as for a
    /// long poll. Without it, `http.timeout`.
    ///
    /// An answer that streams goes on after the method returned, so it is never cut.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/reports/export", async |ctx: Context| ctx.response.send(json!([])))
    ///     .timeout(2.minutes());
    /// Route::get("/events/poll", async |ctx: Context| ctx.response.send(json!([])))
    ///     .timeout(None);
    /// ```
    pub fn timeout(self, timeout: impl Into<Option<Duration>>) -> Self {
        let timeout = timeout.into();

        change(self.id, |route| route.limits.timeout = Some(timeout));
        self
    }

    /// Limit how many requests each client may make to the route, and the route leaves
    /// the limit of `http.rate_limit`. It counts the request before its body is read and
    /// before the middlewares, so a client past it sends no form to the disk. A limit
    /// whose `.by()` or `.allow()` is a closure counts as a middleware instead, after the
    /// ones given before it, as the closure may read the body or the user that a
    /// middleware found. `RateLimit::none()` takes the route out of every limit, of its
    /// groups too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::post("/messages", async |ctx: Context| ctx.response.status(201).send(json!({})))
    ///     .rate_limit(RateLimit::per_minute(60));
    ///
    /// Route::get("/health", async |ctx: Context| ctx.response.send("ok")).rate_limit(RateLimit::none());
    /// ```
    pub fn rate_limit(self, limit: RateLimit) -> Self {
        change(self.id, |route| route.own_rate_limit(limit));
        self
    }

    /// Change the headers of security of the route, over the ones of `http.helmet`.
    /// `Helmet::off()` sends none of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::get("/widget", async |ctx: Context| ctx.response.html("<p>Hi</p>"))
    ///     .helmet(Helmet::new().x_frame_options(None));
    /// ```
    pub fn helmet(self, helmet: Helmet) -> Self {
        change(self.id, |route| route.helmet = Some(helmet));
        self
    }
}

/// The routes created inside `Route::group()`. Its functions change each of them.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::group(|| {
///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).name("admin.orders");
/// })
/// .prefix("/admin"); // GET /admin/orders
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteGroup {
    id: usize,
}

impl RouteGroup {
    /// Put a prefix before the path of each route of the group.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .prefix("/v1");
    /// ```
    pub fn prefix(self, prefix: &str) -> Self {
        self.each(|route| route.prefixes.push(prefix.to_string()));
        self
    }

    /// Run a middleware before the method of each route of the group. Those of an outer
    /// group run first, then those of an inner group, then those of the route.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .middleware(async |ctx: Context| {
    ///     ctx.response.header("X-Area", "admin");
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn middleware<K>(self, middleware: impl IntoMiddleware<K>) -> Self {
        let middleware = middleware.into_use();
        let group = self.id;

        self.each(|route| {
            route.insert_for_group(group, Kind::Middleware, |route, at| {
                route.middlewares.insert(at, middleware.clone());
            });
        });
        self
    }

    /// Change the body of the answer of each route of the group.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .interceptor(async |ctx: Context| Ok(json!({ "data": ctx.response.body() })));
    /// ```
    pub fn interceptor<K>(self, interceptor: impl IntoInterceptor<K>) -> Self {
        let interceptor = interceptor.into_use();
        let group = self.id;

        self.each(|route| {
            route.insert_for_group(group, Kind::Interceptor, |route, at| {
                route.interceptors.insert(at, interceptor.clone());
            });
        });
        self
    }

    /// Run a terminator after the answer of each route of the group.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_logger::Log;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .terminator(async |ctx: Context| {
    ///     Log::info(format!("answered {}", ctx.response.status_code()));
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn terminator<K>(self, terminator: impl IntoTerminator<K>) -> Self {
        let terminator = terminator.into_use();
        let group = self.id;

        self.each(|route| {
            route.insert_for_group(group, Kind::Terminator, |route, at| {
                route.terminators.insert(at, terminator.clone());
            });
        });
        self
    }

    /// Put each route of the group under these tags in the OpenAPI document, after the
    /// tags of the route.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .tags(["orders"]);
    /// ```
    pub fn tags<T: Into<String>>(self, tags: impl IntoIterator<Item = T>) -> Self {
        let tags: Vec<String> = tags.into_iter().map(Into::into).collect();

        self.each(|route| tags.iter().for_each(|tag| route.doc.tag(tag.clone())));
        self
    }

    /// Say in the OpenAPI document that each route of the group needs a security scheme
    /// of `openapi.security_schemes`, as `bearer`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/me", async |ctx: Context| ctx.response.send(json!({})));
    /// })
    /// .security("bearer");
    /// ```
    pub fn security(self, name: &str) -> Self {
        self.each(|route| route.doc.secure(name.to_string()));
        self
    }

    /// Change the biggest body of each route of the group, in bytes, unless the route or
    /// an inner group changed it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::post("/imports", async |ctx: Context| ctx.response.status(202).send(()));
    /// })
    /// .body_limit(10.megabytes());
    /// ```
    pub fn body_limit(self, bytes: usize) -> Self {
        let limits = Limits {
            body: Some(bytes),
            ..Limits::default()
        };

        self.each(|route| route.limits.inherit(limits));
        self
    }

    /// Change the biggest body of a form with files of each route of the group, in bytes,
    /// unless the route or an inner group changed it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::post("/videos", async |ctx: Context| ctx.response.status(201).send(()));
    /// })
    /// .upload_limit(500.megabytes());
    /// ```
    pub fn upload_limit(self, bytes: usize) -> Self {
        let limits = Limits {
            upload: Some(bytes),
            ..Limits::default()
        };

        self.each(|route| route.limits.inherit(limits));
        self
    }

    /// Change how long the middlewares and the method of each route of the group may take,
    /// unless the route or an inner group changed it. `None` takes the limit away.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/reports", async |ctx: Context| ctx.response.send(json!([])));
    /// })
    /// .timeout(2.minutes());
    /// ```
    pub fn timeout(self, timeout: impl Into<Option<Duration>>) -> Self {
        let limits = Limits {
            timeout: Some(timeout.into()),
            ..Limits::default()
        };

        self.each(|route| route.limits.inherit(limits));
        self
    }

    /// Limit how many requests each client may make to each route of the group, as
    /// `.rate_limit()` of a route: before the body, or, with a closure, before the
    /// middlewares of the group given after it. A route with a limit of its own has
    /// both, and a route or an inner group with `RateLimit::none()` has neither. Its routes
    /// leave the limit of `http.rate_limit`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/api/orders", async |ctx: Context| ctx.response.send(json!([])));
    ///     Route::get("/api/health", async |ctx: Context| ctx.response.send("ok")).rate_limit(RateLimit::none());
    /// })
    /// .rate_limit(RateLimit::per_minute(120));
    /// ```
    pub fn rate_limit(self, limit: RateLimit) -> Self {
        let group = self.id;
        let none = limit.none;
        let limit = Arc::new(limit);

        self.each(|route| {
            if route.rate_limit_none {
                return;
            }

            if none {
                // A limit of the route, or of an inner group, is closer and stays.
                route.rate_limit_none = route.rate_limits.is_empty();
                return;
            }

            route.insert_for_group(group, Kind::Middleware, |route, at| {
                let middleware: Arc<dyn AnyMiddleware> = Arc::clone(&limit) as _;

                route.middlewares.insert(at, Use::Value(middleware));
            });
            route.rate_limits.push(Arc::clone(&limit));
        });
        self
    }

    /// Change the headers of security of each route of the group, over the ones of
    /// `http.helmet`. A route or an inner group that changes the same header keeps its
    /// own.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// Route::group(|| {
    ///     Route::get("/embed/orders", async |ctx: Context| ctx.response.html("<p>Orders</p>"));
    /// })
    /// .helmet(Helmet::new().x_frame_options(None));
    /// ```
    pub fn helmet(self, helmet: Helmet) -> Self {
        self.each(|route| match &mut route.helmet {
            Some(own) => own.inherit(&helmet),
            None => route.helmet = Some(helmet.clone()),
        });
        self
    }

    fn each(self, mut change: impl FnMut(&mut Definition)) {
        let mut registry = registry();
        let ids = registry.groups.get(self.id).cloned().unwrap_or_default();

        for id in ids {
            if let Some(route) = registry.routes.get_mut(id) {
                change(route);
            }
        }

        registry.changed();
    }
}

/// The methods of a controller that `Route::resource()` turns into routes.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[controller]
/// pub struct OrderController;
///
/// #[controller]
/// impl OrderController {
///     pub async fn index(&self, ctx: Context) -> Result<Response> {
///         ctx.response.send(json!([]))
///     }
///
///     pub async fn delete(&self, ctx: Context) -> Result<Response> {
///         ctx.response.status(204).send(())
///     }
/// }
///
/// Route::resource::<OrderController>("orders").only([RouteResourceType::Index]);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RouteResourceType {
    /// `GET /orders`, the list.
    Index,
    /// `POST /orders`, to create one.
    Store,
    /// `GET /orders/:id`, one of them.
    Show,
    /// `PUT /orders/:id`, to change one.
    Update,
    /// `DELETE /orders/:id`, to remove one.
    Delete,
}

/// The routes of `Route::resource()`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[controller]
/// pub struct OrderController;
///
/// #[controller]
/// impl OrderController {
///     pub async fn index(&self, ctx: Context) -> Result<Response> {
///         ctx.response.send(json!([]))
///     }
/// }
///
/// Route::resource::<OrderController>("orders").except([RouteResourceType::Delete]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteResource {
    routes: Vec<(RouteResourceType, Route)>,
}

impl RouteResource {
    /// Keep only these routes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").only([RouteResourceType::Index, RouteResourceType::Show]);
    /// ```
    pub fn only(self, kinds: impl IntoIterator<Item = RouteResourceType>) -> Self {
        let kinds: Vec<RouteResourceType> = kinds.into_iter().collect();

        self.remove(|kind| !kinds.contains(&kind))
    }

    /// Remove these routes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").except([RouteResourceType::Delete]);
    /// ```
    pub fn except(self, kinds: impl IntoIterator<Item = RouteResourceType>) -> Self {
        let kinds: Vec<RouteResourceType> = kinds.into_iter().collect();

        self.remove(|kind| kinds.contains(&kind))
    }

    /// Run a middleware before the method of each route of the resource.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").middleware(async |ctx: Context| {
    ///     ctx.response.header("X-Resource", "orders");
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn middleware<K>(self, middleware: impl IntoMiddleware<K>) -> Self {
        let middleware = middleware.into_use();

        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.middlewares.push(middleware.clone())
            });
        }

        self
    }

    /// Change the body of the answer of each route of the resource.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders")
    ///     .interceptor(async |ctx: Context| Ok(json!({ "data": ctx.response.body() })));
    /// ```
    pub fn interceptor<K>(self, interceptor: impl IntoInterceptor<K>) -> Self {
        let interceptor = interceptor.into_use();

        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.interceptors.push(interceptor.clone())
            });
        }

        self
    }

    /// Run a terminator after the answer of each route of the resource.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_logger::Log;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").terminator(async |ctx: Context| {
    ///     Log::info(format!("answered {}", ctx.response.status_code()));
    ///
    ///     Ok(())
    /// });
    /// ```
    pub fn terminator<K>(self, terminator: impl IntoTerminator<K>) -> Self {
        let terminator = terminator.into_use();

        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.terminators.push(terminator.clone())
            });
        }

        self
    }

    /// Put each route of the resource under these tags in the OpenAPI document.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").tags(["orders"]);
    /// ```
    pub fn tags<T: Into<String>>(self, tags: impl IntoIterator<Item = T>) -> Self {
        let tags: Vec<String> = tags.into_iter().map(Into::into).collect();

        for (_, route) in &self.routes {
            change(route.id, |definition| {
                tags.iter().for_each(|tag| definition.doc.tag(tag.clone()));
            });
        }

        self
    }

    /// Say in the OpenAPI document that each route of the resource needs a security
    /// scheme of `openapi.security_schemes`, as `bearer`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").security("bearer");
    /// ```
    pub fn security(self, name: &str) -> Self {
        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.doc.secure(name.to_string())
            });
        }

        self
    }

    /// Change the biggest body of each route of the resource, in bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct OrderController;
    ///
    /// #[controller]
    /// impl OrderController {
    ///     pub async fn store(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.status(201).send(json!({}))
    ///     }
    /// }
    ///
    /// Route::resource::<OrderController>("orders").body_limit(2.megabytes());
    /// ```
    pub fn body_limit(self, bytes: usize) -> Self {
        for (_, route) in &self.routes {
            change(route.id, |definition| definition.limits.body = Some(bytes));
        }

        self
    }

    /// Change the biggest body of a form with files of each route of the resource, in
    /// bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct PhotoController;
    ///
    /// #[controller]
    /// impl PhotoController {
    ///     pub async fn store(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.status(201).send(json!({}))
    ///     }
    /// }
    ///
    /// Route::resource::<PhotoController>("photos").upload_limit(50.megabytes());
    /// ```
    pub fn upload_limit(self, bytes: usize) -> Self {
        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.limits.upload = Some(bytes)
            });
        }

        self
    }

    /// Change how long the middlewares and the method of each route of the resource may
    /// take. `None` takes the limit away.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct ReportController;
    ///
    /// #[controller]
    /// impl ReportController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<ReportController>("reports").timeout(2.minutes());
    /// ```
    pub fn timeout(self, timeout: impl Into<Option<Duration>>) -> Self {
        let timeout = timeout.into();

        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.limits.timeout = Some(timeout);
            });
        }

        self
    }

    /// Limit how many requests each client may make to each route of the resource, as
    /// `.rate_limit()` of a route.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct NoteController;
    ///
    /// #[controller]
    /// impl NoteController {
    ///     pub async fn index(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.send(json!([]))
    ///     }
    /// }
    ///
    /// Route::resource::<NoteController>("notes").rate_limit(RateLimit::per_minute(60));
    /// ```
    pub fn rate_limit(self, limit: RateLimit) -> Self {
        for (_, route) in &self.routes {
            let limit = limit.clone();

            change(route.id, |definition| definition.own_rate_limit(limit));
        }

        self
    }

    /// Change the headers of security of each route of the resource, over the ones of
    /// `http.helmet`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// #[controller]
    /// pub struct WidgetController;
    ///
    /// #[controller]
    /// impl WidgetController {
    ///     pub async fn show(&self, ctx: Context) -> Result<Response> {
    ///         ctx.response.html("<p>Hi</p>")
    ///     }
    /// }
    ///
    /// Route::resource::<WidgetController>("widgets").helmet(Helmet::new().x_frame_options(None));
    /// ```
    pub fn helmet(self, helmet: Helmet) -> Self {
        for (_, route) in &self.routes {
            change(route.id, |definition| {
                definition.helmet = Some(helmet.clone());
            });
        }

        self
    }

    fn remove(self, remove: impl Fn(RouteResourceType) -> bool) -> Self {
        for (kind, route) in &self.routes {
            if remove(*kind) {
                change(route.id, |definition| definition.deleted = true);
            }
        }

        self
    }
}

/// A route, as `Route::list()` gives it.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::post("/orders", async |ctx: Context| ctx.response.send(json!({})));
///
/// let route = &Route::list()[0];
///
/// assert_eq!(route.url, "/orders");
/// assert_eq!(route.handler, "closure");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RouteJson {
    /// The path, with the prefixes of the groups, as `/v1/orders/:id`.
    pub url: String,
    /// The methods, as `["GET", "HEAD"]`, or `["WS"]` for a WebSocket.
    pub methods: Vec<String>,
    /// The name, given by `.name()`.
    pub name: Option<String>,
    /// The method that answers, as `OrderController::show`, or `closure`.
    pub handler: String,
    /// What runs around the method, the global ones first, by name.
    pub middlewares: MiddlewareRecord,
}

/// The middlewares, the interceptors and the terminators of a route, in the order they run,
/// the global ones first. Each one is its name: the one that the route gave, as `session`,
/// the one of its struct, as `PreventRequestForgery`, or `closure`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::get("/orders", async |ctx: Context| ctx.response.send(()))
///     .middleware("session")
///     .rate_limit(RateLimit::per_minute(60));
///
/// let record = &Route::list()[0].middlewares;
///
/// assert_eq!(record.middlewares, ["session", "RateLimit"]);
/// assert!(record.terminators.is_empty());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct MiddlewareRecord {
    /// The middlewares.
    pub middlewares: Vec<String>,
    /// The interceptors.
    pub interceptors: Vec<String>,
    /// The terminators.
    pub terminators: Vec<String>,
}

fn add(definition: Definition) -> Route {
    let open = OPEN.with_borrow(Clone::clone);
    let mut registry = registry();
    let id = registry.routes.len();

    registry.routes.push(definition);
    registry.changed();

    for group in open {
        if let Some(routes) = registry.groups.get_mut(group) {
            routes.push(id);
        }
    }

    Route { id }
}

/// Add routes that belong to none of the open groups.
pub(crate) fn outside_groups<T>(routes: impl FnOnce() -> T) -> T {
    let open = OPEN.take();
    let result = routes();

    OPEN.set(open);
    result
}

fn change(id: usize, change: impl FnOnce(&mut Definition)) {
    let mut registry = registry();

    if let Some(route) = registry.routes.get_mut(id) {
        change(route);
    }

    registry.changed();
}

/// A route, as the OpenAPI document reads it.
pub(crate) struct Documented {
    pub(crate) url: String,
    pub(crate) methods: Vec<Method>,
    pub(crate) name: Option<String>,
    pub(crate) handler: Erased,
    pub(crate) doc: RouteDoc,
}

/// The routes, for the OpenAPI document, with the version of the registry.
pub(crate) fn documented() -> (u64, Vec<Documented>) {
    let registry = registry();
    let routes = registry
        .routes
        .iter()
        .filter(|route| !route.deleted && !route.doc.hidden && !route.fallback)
        .map(|route| Documented {
            url: route.url(),
            methods: route.methods.clone(),
            name: route.name.clone(),
            handler: route.handler.clone(),
            doc: route.doc.clone(),
        })
        .collect();

    (registry.version, routes)
}

/// Build the table again in the next request, as after `Server::middleware()`.
pub(crate) fn changed() {
    registry().changed();
}

/// The routes, ready to answer.
pub(crate) struct Table {
    trees: Vec<(Method, Tree)>,
    routes: Vec<Arc<Compiled>>,
    /// The parts of the prefix of each fallback, as `admin` and `:team`, and its route.
    fallbacks: Vec<(Vec<String>, usize)>,
    /// The ones of every request.
    pub(crate) globals: Known,
}

/// A route, ready to answer.
pub(crate) struct Compiled {
    pub(crate) url: String,
    pub(crate) name: Option<String>,
    pub(crate) endpoint: Arc<dyn Endpoint>,
    /// The schemas of the answers with a type, for `send()`.
    pub(crate) answers: Option<Arc<Answers>>,
    pub(crate) middlewares: Vec<Arc<dyn AnyMiddleware>>,
    pub(crate) interceptors: Vec<Arc<dyn AnyInterceptor>>,
    pub(crate) terminators: Vec<Arc<dyn AnyTerminator>>,
    pub(crate) data: Vec<Shared>,
    pub(crate) limits: Limits,
    pub(crate) helmet: Option<Helmet>,
    /// The route leaves the limit of `http.rate_limit`.
    pub(crate) rate_limited: bool,
    /// The limits of the route, of its groups too.
    pub(crate) rate_limits: Vec<Arc<RateLimit>>,
    names: Arc<[String]>,
}

/// The route of a request and its parameters.
pub(crate) struct Matched<'a> {
    pub(crate) route: &'a Arc<Compiled>,
    pub(crate) params: Params,
}

impl Table {
    /// Find the route of a method and a path.
    pub(crate) fn find(
        &self,
        method: &Method,
        path: &str,
    ) -> std::result::Result<Matched<'_>, Miss> {
        let tree = self
            .trees
            .iter()
            .find(|(each, _)| each == method)
            .map(|(_, tree)| tree)
            .ok_or(Miss::NotFound)?;
        let Found {
            route: index,
            values,
        } = tree.find(path)?;
        let route = self.routes.get(index).ok_or(Miss::NotFound)?;

        Ok(Matched {
            route,
            params: Params::new(Arc::clone(&route.names), values),
        })
    }

    /// The fallback of a path that no route nor file has: the one of the longest prefix
    /// of the path, for `GET` and `HEAD`.
    pub(crate) fn fallback(
        &self,
        method: &Method,
        path: &str,
    ) -> std::result::Result<Option<Matched<'_>>, Miss> {
        if *method != Method::GET && *method != Method::HEAD || self.fallbacks.is_empty() {
            return Ok(None);
        }

        let parts = path::decoded(path)?;
        let parts: Vec<&str> = parts
            .iter()
            .map(AsRef::as_ref)
            .filter(|part| !part.is_empty())
            .collect();
        // The longest prefix wins, and then the one with more fixed parts, as `/teams/admin`
        // over `/teams/:team`.
        let found = self
            .fallbacks
            .iter()
            .filter_map(|(scope, index)| {
                let mut names = Vec::new();
                let mut values = SmallVec::new();

                if scope.len() > parts.len() {
                    return None;
                }

                for (each, part) in scope.iter().zip(&parts) {
                    match each.strip_prefix(':') {
                        Some(name) => {
                            names.push(name.to_string());
                            values.push((*part).to_string());
                        }
                        None if each == part => {}
                        None => return None,
                    }
                }

                Some((
                    (scope.len(), scope.len() - names.len()),
                    *index,
                    names,
                    values,
                ))
            })
            .max_by_key(|(rank, ..)| *rank);
        let Some((_, index, names, values)) = found else {
            return Ok(None);
        };
        let Some(route) = self.routes.get(index) else {
            return Ok(None);
        };

        Ok(Some(Matched {
            route,
            params: Params::new(names.into(), values),
        }))
    }

    /// The route with the name: the last one, when two have it, as Laravel.
    pub(crate) fn named(&self, name: &str) -> Option<&Compiled> {
        self.routes
            .iter()
            .rev()
            .find(|route| route.name.as_deref() == Some(name))
            .map(AsRef::as_ref)
    }
}

/// Changes each time the routes do, so a thread knows that its table is an old one.
static VERSION: AtomicU64 = AtomicU64::new(1);

/// What the table of a thread was built from: the version of the routes and of the config.
type Built = (u64, u64);

thread_local! {
    /// Each request reads the table, so each thread keeps it, and takes no lock while
    /// nothing changes.
    static KEPT: RefCell<Option<(Built, Arc<Table>)>> = const { RefCell::new(None) };
}

/// The table of the current routes, built again when they changed.
pub(crate) fn table() -> Result<Arc<Table>> {
    // Read before the table, so a change in the middle is seen by the next request.
    let now = (
        VERSION.load(Ordering::Acquire),
        athenna_config::__private::version(),
    );
    let kept = KEPT.with_borrow(|kept| {
        kept.as_ref()
            .filter(|(built, _)| *built == now)
            .map(|(_, table)| Arc::clone(table))
    });

    if let Some(table) = kept {
        return Ok(table);
    }

    let table = current()?;

    KEPT.set(Some((now, Arc::clone(&table))));

    Ok(table)
}

/// The table that every thread shares.
fn current() -> Result<Arc<Table>> {
    let docs = docs();
    let registry = registry();
    let mut cached = TABLE.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some((version, prefix, table)) = &*cached
        && *version == registry.version
        && *prefix == docs
    {
        return Ok(Arc::clone(table));
    }

    let table = Arc::new(build(&registry, docs.as_deref())?);

    *cached = Some((registry.version, docs, Arc::clone(&table)));

    Ok(table)
}

/// The path of Swagger UI, when it answers.
fn docs() -> Option<String> {
    #[cfg(feature = "swagger")]
    return crate::swagger::prefix();

    #[cfg(not(feature = "swagger"))]
    None
}

fn build(registry: &Registry, docs: Option<&str>) -> Result<Table> {
    let mut trees: Vec<(Method, Tree)> = Vec::new();
    let mut routes = Vec::new();
    let mut fallbacks: Vec<(Vec<String>, usize)> = Vec::new();
    let mut mistakes = Vec::new();
    let globals = Known::read(&mut mistakes);

    for definition in registry.routes.iter().filter(|route| !route.deleted) {
        let url = definition.url();
        let pattern = match Pattern::parse(&url) {
            Ok(pattern) => pattern,
            Err(mistake) => {
                mistakes.push(mistake);
                continue;
            }
        };
        let index = routes.len();
        let mut taken: Vec<(String, &str)> = Vec::new();

        // A fallback answers what the trees do not have.
        if definition.fallback {
            let scope: Vec<String> = url
                .split('/')
                .filter(|part| !part.is_empty())
                .map(ToString::to_string)
                .collect();

            if fallbacks.iter().any(|(each, _)| *each == scope) {
                mistakes.push(format!("two fallbacks answer the paths under {url}"));
            }

            fallbacks.push((scope, index));
        }

        for method in definition.methods.iter().filter(|_| !definition.fallback) {
            let position = match trees.iter().position(|(each, _)| each == method) {
                Some(position) => position,
                None => {
                    trees.push((method.clone(), Tree::default()));
                    trees.len() - 1
                }
            };

            if let Err(other) = trees[position].1.insert(&pattern, index) {
                let other = routes
                    .get(other)
                    .map_or(url.as_str(), |route: &Arc<Compiled>| &route.url);

                taken.push((method.to_string(), other));
            }
        }

        if !taken.is_empty() {
            let methods: Vec<&str> = taken.iter().map(|(method, _)| method.as_str()).collect();
            let mut others: Vec<&str> = taken.iter().map(|(_, other)| *other).collect();

            others.dedup();
            mistakes.push(format!(
                "the route {} {url} has the same path as {}",
                methods.join(", "),
                others.join(" and ")
            ));
        }

        let methods: Vec<String> = definition.methods.iter().map(ToString::to_string).collect();
        let mut missing = |problem: String| {
            mistakes.push(format!(
                "the route {} {url} uses {problem}",
                methods.join(", ")
            ));
        };
        let middlewares = definition
            .middlewares
            .iter()
            .filter_map(|used| globals.middleware(used).map_err(&mut missing).ok())
            .collect();
        let interceptors = definition
            .interceptors
            .iter()
            .filter_map(|used| globals.interceptor(used).map_err(&mut missing).ok())
            .collect();
        let terminators = definition
            .terminators
            .iter()
            .filter_map(|used| globals.terminator(used).map_err(&mut missing).ok())
            .collect();

        routes.push(Arc::new(Compiled {
            // The span and the logs show a fixed label, never the path of the request.
            url: definition.shown_url(),
            name: definition.name.clone(),
            endpoint: Arc::clone(&definition.handler.endpoint),
            answers: Answers::build((definition.handler.described.answers)()),
            middlewares,
            interceptors,
            terminators,
            data: definition.data.clone(),
            limits: definition.limits,
            helmet: definition.helmet.clone(),
            rate_limited: definition.rate_limited(),
            rate_limits: definition.rate_limits_in_order(),
            names: pattern.names.into(),
        }));
    }

    // A route of the project at the same path wins.
    #[cfg(feature = "swagger")]
    for (url, handler) in docs.map(crate::swagger::routes).unwrap_or_default() {
        let Ok(pattern) = Pattern::parse(&url) else {
            continue;
        };
        let index = routes.len();
        let mut answers = false;

        for method in [Method::GET, Method::HEAD] {
            let position = match trees.iter().position(|(each, _)| *each == method) {
                Some(position) => position,
                None => {
                    trees.push((method, Tree::default()));
                    trees.len() - 1
                }
            };

            answers |= trees[position].1.insert(&pattern, index).is_ok();
        }

        if answers {
            routes.push(Arc::new(Compiled {
                url,
                name: None,
                endpoint: handler.endpoint,
                answers: None,
                middlewares: Vec::new(),
                interceptors: Vec::new(),
                terminators: Vec::new(),
                data: Vec::new(),
                limits: Limits::default(),
                helmet: None,
                rate_limited: false,
                rate_limits: Vec::new(),
                names: pattern.names.into(),
            }));
        }
    }

    #[cfg(not(feature = "swagger"))]
    let _ = docs;

    if !mistakes.is_empty() {
        return Err(Exception::new(format!(
            "The routes have {} mistake(s): {}.",
            mistakes.len(),
            mistakes.join("; ")
        ))
        .code("E_ROUTE_DEFINITION")
        .help("Fix the routes file: each route has one method and path, a parameter is a whole part, as `/orders/:id`, and each name of a middleware, an interceptor or a terminator exists.")
        .details(mistakes));
    }

    Ok(Table {
        trees,
        routes,
        fallbacks,
        globals,
    })
}
