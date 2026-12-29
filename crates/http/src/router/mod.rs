//! The routes of the application.

pub(crate) mod path;

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use athenna_common::{Exception, Result, Str, Value};
use http::Method;
use serde::Serialize;

use crate::answers::Answers;
use crate::context::Context;
use crate::handler::{Endpoint, Erased, Handler, ResourceController, erase};
use crate::middleware::{
    AnyInterceptor, AnyMiddleware, AnyTerminator, IntoInterceptor, IntoMiddleware, IntoTerminator,
    Kind, Known, Use,
};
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
        }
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
        let prefixes: Vec<String> = self.prefixes.iter().rev().cloned().collect();

        path::join(&prefixes, &self.path)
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
        registry()
            .routes
            .iter()
            .filter(|route| !route.deleted)
            .map(|route| RouteJson {
                url: route.url(),
                methods: route.methods.iter().map(ToString::to_string).collect(),
                name: route.name.clone(),
                handler: route.handler.name.clone(),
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

    fn each(self, mut change: impl FnMut(&mut Definition)) {
        let mut registry = registry();
        let ids = registry.groups.get(self.id).cloned().unwrap_or_default();

        for id in ids {
            if let Some(route) = registry.routes.get_mut(id) {
                change(route);
            }
        }

        registry.version += 1;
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
    /// The methods, as `["GET", "HEAD"]`.
    pub methods: Vec<String>,
    /// The name, given by `.name()`.
    pub name: Option<String>,
    /// The method that answers, as `OrderController::show`, or `closure`.
    pub handler: String,
}

fn add(definition: Definition) -> Route {
    let open = OPEN.with_borrow(Clone::clone);
    let mut registry = registry();
    let id = registry.routes.len();

    registry.routes.push(definition);
    registry.version += 1;

    for group in open {
        if let Some(routes) = registry.groups.get_mut(group) {
            routes.push(id);
        }
    }

    Route { id }
}

fn change(id: usize, change: impl FnOnce(&mut Definition)) {
    let mut registry = registry();

    if let Some(route) = registry.routes.get_mut(id) {
        change(route);
    }

    registry.version += 1;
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
        .filter(|route| !route.deleted && !route.doc.hidden)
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
    registry().version += 1;
}

/// The routes, ready to answer.
pub(crate) struct Table {
    trees: Vec<(Method, Tree)>,
    routes: Vec<Compiled>,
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
    names: Vec<String>,
}

/// The route of a request and its parameters.
pub(crate) struct Matched<'a> {
    pub(crate) route: &'a Compiled,
    /// Where the route is in the table, for `Table::route()`.
    pub(crate) index: usize,
    pub(crate) params: Value,
    /// The size of the longest parameter.
    pub(crate) longest: usize,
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
        let longest = values.iter().map(String::len).max().unwrap_or(0);
        let params = route
            .names
            .iter()
            .cloned()
            .zip(values.into_iter().map(Value::from))
            .collect::<serde_json::Map<_, _>>()
            .into();

        Ok(Matched {
            route,
            index,
            params,
            longest,
        })
    }

    /// A route that `find()` gave.
    pub(crate) fn route(&self, index: usize) -> Option<&Compiled> {
        self.routes.get(index)
    }
}

/// The table of the current routes, built again when they changed.
pub(crate) fn table() -> Result<Arc<Table>> {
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

        for method in &definition.methods {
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
                    .map_or(url.as_str(), |route: &Compiled| &route.url);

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

        routes.push(Compiled {
            url,
            name: definition.name.clone(),
            endpoint: Arc::clone(&definition.handler.endpoint),
            answers: Answers::build((definition.handler.described.answers)()),
            middlewares,
            interceptors,
            terminators,
            data: definition.data.clone(),
            names: pattern.names,
        });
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
            routes.push(Compiled {
                url,
                name: None,
                endpoint: handler.endpoint,
                answers: None,
                middlewares: Vec::new(),
                interceptors: Vec::new(),
                terminators: Vec::new(),
                data: Vec::new(),
                names: pattern.names,
            });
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
        globals,
    })
}
