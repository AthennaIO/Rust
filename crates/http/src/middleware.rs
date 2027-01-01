//! What runs around the method of a route: middlewares before it or around it, interceptors
//! after it and terminators after the answer is sent.

use std::any::type_name;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use athenna_common::{Result, Value};
use athenna_ioc::{Ioc, Service};
use linkme::distributed_slice;

use crate::context::Context;
use crate::router::MiddlewareRecord;

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What runs before the method of a route, as a check of authentication, or around it, as
/// a measure of its time.
///
/// An error stops the request, and the handler of errors answers it. An answer sent with
/// `ctx.response`, as a redirect, stops it too. [`Context::next()`] runs the rest of the
/// request in the middle of it, so the code after it sees the answer. A struct with
/// `#[middleware]` is found by its name, and a closure works as well, so a function may
/// return one that keeps a parameter.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[middleware(name = "auth")]
/// pub struct AuthMiddleware;
///
/// impl Middleware for AuthMiddleware {
///     async fn handle(&self, ctx: Context) -> Result<()> {
///         let Some(token) = ctx.request.header("authorization") else {
///             return Err(UnauthorizedException::new("Send a token."));
///         };
///
///         ctx.data.set("token", token.to_string());
///
///         Ok(())
///     }
/// }
///
/// pub fn can(permission: &str) -> impl Middleware {
///     let permission = permission.to_string();
///
///     move |ctx: Context| {
///         let permission = permission.clone();
///
///         async move {
///             let token = ctx.data.get::<String>("token")?;
///
///             if !token.contains(&permission) {
///                 return Err(ForbiddenException::new("You cannot do it."));
///             }
///
///             Ok(())
///         }
///     }
/// }
///
/// Route::post("/orders", async |ctx: Context| ctx.response.status(201).send(json!({})))
///     .middleware("auth")
///     .middleware(can("orders:write"));
/// ```
pub trait Middleware: Send + Sync + 'static {
    /// Check or prepare the request, before the method, or run around it with
    /// `ctx.next().await`.
    ///
    /// # Errors
    ///
    /// When the request must stop, as without a token. The handler of errors answers it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// struct Version;
    ///
    /// impl Middleware for Version {
    ///     async fn handle(&self, ctx: Context) -> Result<()> {
    ///         ctx.response.header("X-Version", "1.0.0");
    ///
    ///         Ok(())
    ///     }
    /// }
    /// ```
    fn handle(&self, ctx: Context) -> impl Future<Output = Result<()>> + Send;
}

impl<F, Fut> Middleware for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send,
{
    fn handle(&self, ctx: Context) -> impl Future<Output = Result<()>> + Send {
        self(ctx)
    }
}

/// What changes the body of the answer, after the method, as an envelope around every
/// answer of an API.
///
/// It reads the body with `ctx.response.body()` and the status with
/// `ctx.response.status_code()`, and returns the new body: a text keeps its type, and any
/// other value becomes JSON. An empty answer, bytes and a file pass untouched.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// #[interceptor(name = "envelope")]
/// pub struct Envelope;
///
/// impl Interceptor for Envelope {
///     async fn intercept(&self, ctx: Context) -> Result<Value> {
///         Ok(json!({
///             "status": ctx.response.status_code(),
///             "data": ctx.response.body(),
///         }))
///     }
/// }
///
/// Route::group(|| {
///     Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
/// })
/// .interceptor("envelope");
/// ```
pub trait Interceptor: Send + Sync + 'static {
    /// Give the new body of the answer.
    ///
    /// # Errors
    ///
    /// When the body cannot be changed. The handler of errors answers in its place.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// struct Wrap;
    ///
    /// impl Interceptor for Wrap {
    ///     async fn intercept(&self, ctx: Context) -> Result<Value> {
    ///         Ok(json!({ "data": ctx.response.body() }))
    ///     }
    /// }
    /// ```
    fn intercept(&self, ctx: Context) -> impl Future<Output = Result<Value>> + Send;
}

impl<F, Fut> Interceptor for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value>> + Send,
{
    fn intercept(&self, ctx: Context) -> impl Future<Output = Result<Value>> + Send {
        self(ctx)
    }
}

/// What runs after the answer is sent, as a metric. The client does not wait for it.
///
/// `ctx.response.status_code()` gives the status that was sent, and
/// `ctx.response.response_time()` how long the request took. It runs even when the client
/// went away before the answer.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_logger::Log;
///
/// #[terminator(name = "slow")]
/// pub struct Slow;
///
/// impl Terminator for Slow {
///     async fn terminate(&self, ctx: Context) -> Result<()> {
///         if ctx.response.response_time().as_secs() > 2 {
///             Log::warn(format!("{} was slow", ctx.request.base_url()));
///         }
///
///         Ok(())
///     }
/// }
///
/// Route::get("/reports", async |ctx: Context| ctx.response.send(json!([]))).terminator("slow");
/// ```
pub trait Terminator: Send + Sync + 'static {
    /// Do the work that comes after the answer.
    ///
    /// # Errors
    ///
    /// When the work fails. The error goes to the log of errors, and nothing else.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_logger::Log;
    ///
    /// struct Count;
    ///
    /// impl Terminator for Count {
    ///     async fn terminate(&self, ctx: Context) -> Result<()> {
    ///         Log::info(format!("{} answered {}", ctx.request.base_url(), ctx.response.status_code()));
    ///
    ///         Ok(())
    ///     }
    /// }
    /// ```
    fn terminate(&self, ctx: Context) -> impl Future<Output = Result<()>> + Send;
}

impl<F, Fut> Terminator for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send,
{
    fn terminate(&self, ctx: Context) -> impl Future<Output = Result<()>> + Send {
        self(ctx)
    }
}

/// A middleware with its type erased, so routes keep a list of them.
#[doc(hidden)]
pub trait AnyMiddleware: Send + Sync {
    /// Run it.
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<()>>;

    /// Its name in `route:list`.
    fn name(&self) -> String;
}

impl<M: Middleware> AnyMiddleware for M {
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.handle(ctx))
    }

    fn name(&self) -> String {
        name_of::<M>()
    }
}

/// An interceptor with its type erased.
#[doc(hidden)]
pub trait AnyInterceptor: Send + Sync {
    /// Run it.
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<Value>>;

    /// Its name in `route:list`.
    fn name(&self) -> String;
}

impl<I: Interceptor> AnyInterceptor for I {
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<Value>> {
        Box::pin(self.intercept(ctx))
    }

    fn name(&self) -> String {
        name_of::<I>()
    }
}

/// A terminator with its type erased.
#[doc(hidden)]
pub trait AnyTerminator: Send + Sync {
    /// Run it.
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<()>>;

    /// Its name in `route:list`.
    fn name(&self) -> String;
}

impl<T: Terminator> AnyTerminator for T {
    fn call(&self, ctx: Context) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.terminate(ctx))
    }

    fn name(&self) -> String {
        name_of::<T>()
    }
}

/// The name of a middleware, an interceptor or a terminator in `route:list`: the name of
/// its struct or function, as `PreventRequestForgery`, or `closure`.
fn name_of<T: ?Sized>() -> String {
    let full = type_name::<T>();

    if full.contains("{{closure}}") {
        return "closure".to_string();
    }

    // A struct of the container is inside `Resolved`.
    let inner = full
        .strip_prefix(concat!(module_path!(), "::Resolved<"))
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(full);
    let path = inner.split('<').next().unwrap_or(inner);

    path.rsplit("::").next().unwrap_or(path).to_string()
}

/// What `route:list` shows of a middleware, an interceptor or a terminator.
#[doc(hidden)]
pub trait Shown {
    /// Its name.
    fn shown(&self) -> String;
}

impl Shown for dyn AnyMiddleware {
    fn shown(&self) -> String {
        self.name()
    }
}

impl Shown for dyn AnyInterceptor {
    fn shown(&self) -> String {
        self.name()
    }
}

impl Shown for dyn AnyTerminator {
    fn shown(&self) -> String {
        self.name()
    }
}

/// A struct with `#[middleware]`, `#[interceptor]` or `#[terminator]`, taken from the
/// container in each request.
struct Resolved<T>(PhantomData<fn() -> T>);

impl<M: Middleware + Service> Middleware for Resolved<M> {
    async fn handle(&self, ctx: Context) -> Result<()> {
        Ioc::get::<M>().handle(ctx).await
    }
}

impl<I: Interceptor + Service> Interceptor for Resolved<I> {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ioc::get::<I>().intercept(ctx).await
    }
}

impl<T: Terminator + Service> Terminator for Resolved<T> {
    async fn terminate(&self, ctx: Context) -> Result<()> {
        Ioc::get::<T>().terminate(ctx).await
    }
}

/// One of the three, ready to run.
#[doc(hidden)]
#[derive(Clone)]
pub enum Registered {
    /// A middleware.
    Middleware(Arc<dyn AnyMiddleware>),
    /// An interceptor.
    Interceptor(Arc<dyn AnyInterceptor>),
    /// A terminator.
    Terminator(Arc<dyn AnyTerminator>),
}

impl Registered {
    /// The middleware of a struct with `#[middleware]`.
    #[doc(hidden)]
    pub fn middleware<M: Middleware + Service>() -> Self {
        Self::Middleware(Arc::new(Resolved::<M>(PhantomData)))
    }

    /// The interceptor of a struct with `#[interceptor]`.
    #[doc(hidden)]
    pub fn interceptor<I: Interceptor + Service>() -> Self {
        Self::Interceptor(Arc::new(Resolved::<I>(PhantomData)))
    }

    /// The terminator of a struct with `#[terminator]`.
    #[doc(hidden)]
    pub fn terminator<T: Terminator + Service>() -> Self {
        Self::Terminator(Arc::new(Resolved::<T>(PhantomData)))
    }

    fn kind(&self) -> Kind {
        match self {
            Self::Middleware(_) => Kind::Middleware,
            Self::Interceptor(_) => Kind::Interceptor,
            Self::Terminator(_) => Kind::Terminator,
        }
    }
}

/// What `#[middleware]`, `#[interceptor]` and `#[terminator]` register, when the program is
/// linked.
#[doc(hidden)]
pub struct Registration {
    /// The name that routes use.
    pub name: &'static str,
    /// It runs in every request.
    pub global: bool,
    /// Make it.
    pub build: fn() -> Registered,
}

/// Every middleware, interceptor and terminator with an attribute, from every crate that
/// is linked.
#[doc(hidden)]
#[distributed_slice]
pub static REGISTRATIONS: [Registration];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Kind {
    Middleware,
    Interceptor,
    Terminator,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Middleware => "middleware",
            Self::Interceptor => "interceptor",
            Self::Terminator => "terminator",
        }
    }
}

/// How a route uses one of them: by its name or as a value.
#[doc(hidden)]
pub enum Use<T: ?Sized> {
    /// The name of a struct with an attribute.
    Named(String),
    /// A value or a closure.
    Value(Arc<T>),
}

impl<T: ?Sized + Shown> Use<T> {
    /// Its name in `route:list`: the name that the route gave, or the one of its value.
    pub(crate) fn shown(&self) -> String {
        match self {
            Self::Named(name) => name.clone(),
            Self::Value(value) => value.shown(),
        }
    }
}

impl<T: ?Sized> Clone for Use<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Named(name) => Self::Named(name.clone()),
            Self::Value(value) => Self::Value(Arc::clone(value)),
        }
    }
}

/// A name (`"auth"`), a value that implements [`Middleware`] or a closure. Write
/// `.middleware(x)` and this trait takes it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a middleware",
    note = "give the name of a struct with `#[middleware]`, as `\"auth\"`, a value that implements `Middleware`, or a closure `async |ctx: Context| ... Ok(())`"
)]
pub trait IntoMiddleware<K> {
    #[doc(hidden)]
    fn into_use(self) -> Use<dyn AnyMiddleware>;
}

/// A name (`"envelope"`), a value that implements [`Interceptor`] or a closure.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an interceptor",
    note = "give the name of a struct with `#[interceptor]`, a value that implements `Interceptor`, or a closure that gives `Result<Value>`"
)]
pub trait IntoInterceptor<K> {
    #[doc(hidden)]
    fn into_use(self) -> Use<dyn AnyInterceptor>;
}

/// A name (`"slow"`), a value that implements [`Terminator`] or a closure.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a terminator",
    note = "give the name of a struct with `#[terminator]`, a value that implements `Terminator`, or a closure `async |ctx: Context| ... Ok(())`"
)]
pub trait IntoTerminator<K> {
    #[doc(hidden)]
    fn into_use(self) -> Use<dyn AnyTerminator>;
}

/// Marks the name of a middleware, so the compiler tells a name from a value.
#[doc(hidden)]
#[derive(Debug)]
pub struct ByName;

/// Marks a value, so the compiler tells a name from a value.
#[doc(hidden)]
#[derive(Debug)]
pub struct ByValue;

impl IntoMiddleware<ByName> for &str {
    fn into_use(self) -> Use<dyn AnyMiddleware> {
        Use::Named(self.to_string())
    }
}

impl<M: Middleware> IntoMiddleware<ByValue> for M {
    fn into_use(self) -> Use<dyn AnyMiddleware> {
        Use::Value(Arc::new(self))
    }
}

impl IntoInterceptor<ByName> for &str {
    fn into_use(self) -> Use<dyn AnyInterceptor> {
        Use::Named(self.to_string())
    }
}

impl<I: Interceptor> IntoInterceptor<ByValue> for I {
    fn into_use(self) -> Use<dyn AnyInterceptor> {
        Use::Value(Arc::new(self))
    }
}

impl IntoTerminator<ByName> for &str {
    fn into_use(self) -> Use<dyn AnyTerminator> {
        Use::Named(self.to_string())
    }
}

impl<T: Terminator> IntoTerminator<ByValue> for T {
    fn into_use(self) -> Use<dyn AnyTerminator> {
        Use::Value(Arc::new(self))
    }
}

/// The middlewares, interceptors and terminators of `Server::middleware()` and the others,
/// in the order they were given.
#[derive(Default)]
struct Added {
    middlewares: Vec<Arc<dyn AnyMiddleware>>,
    interceptors: Vec<Arc<dyn AnyInterceptor>>,
    terminators: Vec<Arc<dyn AnyTerminator>>,
}

static ADDED: Mutex<Added> = Mutex::new(Added {
    middlewares: Vec::new(),
    interceptors: Vec::new(),
    terminators: Vec::new(),
});

fn added() -> MutexGuard<'static, Added> {
    ADDED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn add_middleware(middleware: Arc<dyn AnyMiddleware>) {
    added().middlewares.push(middleware);
}

pub(crate) fn add_interceptor(interceptor: Arc<dyn AnyInterceptor>) {
    added().interceptors.push(interceptor);
}

pub(crate) fn add_terminator(terminator: Arc<dyn AnyTerminator>) {
    added().terminators.push(terminator);
}

/// The ones that run in every request, and the ones a route finds by name.
#[derive(Clone, Default)]
pub(crate) struct Known {
    pub(crate) middlewares: Vec<Arc<dyn AnyMiddleware>>,
    pub(crate) interceptors: Vec<Arc<dyn AnyInterceptor>>,
    pub(crate) terminators: Vec<Arc<dyn AnyTerminator>>,
    named: BTreeMap<(Kind, &'static str), Registered>,
    /// The names of the global ones, for `route:list`: the name of the attribute, or the
    /// one of the value given to `Server`.
    globals: MiddlewareRecord,
}

/// The global middlewares, interceptors and terminators, by name, in the order they run.
pub(crate) fn globals() -> MiddlewareRecord {
    Known::read(&mut Vec::new()).globals
}

impl Known {
    /// Read the attributes and the ones of `Server`, with a mistake for each name used
    /// twice. Those of `Server` run first, in their order, then the global attributes by
    /// their name, since the program links them in no order.
    pub(crate) fn read(mistakes: &mut Vec<String>) -> Self {
        let mut known = {
            let added = added();

            Self {
                middlewares: added.middlewares.clone(),
                interceptors: added.interceptors.clone(),
                terminators: added.terminators.clone(),
                named: BTreeMap::new(),
                globals: MiddlewareRecord {
                    middlewares: added.middlewares.iter().map(|each| each.name()).collect(),
                    interceptors: added.interceptors.iter().map(|each| each.name()).collect(),
                    terminators: added.terminators.iter().map(|each| each.name()).collect(),
                },
            }
        };
        let mut globals: Vec<(&'static str, Registered)> = Vec::new();
        let mut seen = BTreeSet::new();

        // The ones of Athenna, which a struct of the project with the same name replaces.
        known.named.insert(
            (Kind::Middleware, "session"),
            Registered::Middleware(Arc::new(crate::session::StartSession)),
        );
        known.named.insert(
            (Kind::Middleware, "signed_url"),
            Registered::Middleware(Arc::new(crate::urls::ValidateSignature::new())),
        );
        known.named.insert(
            (Kind::Middleware, "csrf"),
            Registered::Middleware(Arc::new(crate::csrf::PreventRequestForgery::new())),
        );

        for registration in REGISTRATIONS {
            let built = (registration.build)();
            let key = (built.kind(), registration.name);

            if !seen.insert(key) {
                mistakes.push(format!(
                    "two {}s are named `{}`",
                    key.0.label(),
                    registration.name
                ));
                continue;
            }

            // A global one already runs in every request, so a route does not name it.
            if registration.global {
                globals.push((registration.name, built));
            } else {
                known.named.insert(key, built);
            }
        }

        globals.sort_by_key(|(name, _)| *name);

        for (name, global) in globals {
            let name = name.to_string();

            match global {
                Registered::Middleware(middleware) => {
                    known.middlewares.push(middleware);
                    known.globals.middlewares.push(name);
                }
                Registered::Interceptor(interceptor) => {
                    known.interceptors.push(interceptor);
                    known.globals.interceptors.push(name);
                }
                Registered::Terminator(terminator) => {
                    known.terminators.push(terminator);
                    known.globals.terminators.push(name);
                }
            }
        }

        known
    }

    /// The middleware of a route, or a mistake when its name does not exist.
    pub(crate) fn middleware(
        &self,
        used: &Use<dyn AnyMiddleware>,
    ) -> std::result::Result<Arc<dyn AnyMiddleware>, String> {
        match used {
            Use::Value(value) => Ok(Arc::clone(value)),
            Use::Named(name) => match self.named.get(&(Kind::Middleware, name.as_str())) {
                Some(Registered::Middleware(middleware)) => Ok(Arc::clone(middleware)),
                _ => Err(missing(Kind::Middleware, name)),
            },
        }
    }

    /// The interceptor of a route, or a mistake when its name does not exist.
    pub(crate) fn interceptor(
        &self,
        used: &Use<dyn AnyInterceptor>,
    ) -> std::result::Result<Arc<dyn AnyInterceptor>, String> {
        match used {
            Use::Value(value) => Ok(Arc::clone(value)),
            Use::Named(name) => match self.named.get(&(Kind::Interceptor, name.as_str())) {
                Some(Registered::Interceptor(interceptor)) => Ok(Arc::clone(interceptor)),
                _ => Err(missing(Kind::Interceptor, name)),
            },
        }
    }

    /// The terminator of a route, or a mistake when its name does not exist.
    pub(crate) fn terminator(
        &self,
        used: &Use<dyn AnyTerminator>,
    ) -> std::result::Result<Arc<dyn AnyTerminator>, String> {
        match used {
            Use::Value(value) => Ok(Arc::clone(value)),
            Use::Named(name) => match self.named.get(&(Kind::Terminator, name.as_str())) {
                Some(Registered::Terminator(terminator)) => Ok(Arc::clone(terminator)),
                _ => Err(missing(Kind::Terminator, name)),
            },
        }
    }
}

fn missing(kind: Kind, name: &str) -> String {
    format!(
        "the {} `{name}`, which does not exist: give it to a struct with `#[{}(name = \"{name}\")]`",
        kind.label(),
        kind.label()
    )
}
