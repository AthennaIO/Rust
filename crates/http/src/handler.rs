//! What answers a route: a method of a controller, or a closure.

use std::any::{TypeId, type_name};
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;

use athenna_common::{Exception, Result};
use athenna_ioc::{Ioc, Service};
use schemars::SchemaGenerator;

use crate::context::Context;
use crate::response::Response;
use crate::router::RouteResourceType;
use crate::schema::{Answer, Parts, RouteSchema};

pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a method returns: `Result<Response>`, or a `Result` whose error becomes an
/// [`Exception`](struct@athenna_common::Exception).
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a method of a route returns `Result<Response>`, not `{Self}`",
    note = "answer with `ctx.response.send(value)`, which gives a `Result<Response>`"
)]
pub trait IntoResult: Send {
    /// The answer, or the error that becomes it.
    fn into_result(self) -> Result<Response>;
}

impl<E: Into<Exception> + Send> IntoResult for std::result::Result<Response, E> {
    fn into_result(self) -> Result<Response> {
        self.map_err(Into::into)
    }
}

/// A method of a controller, as `async fn show(&self, ctx: Context) -> Result<Response>`,
/// with the lifetime of its `&self`.
#[doc(hidden)]
pub trait Method<'a, C: 'a, S: RouteSchema>: Send + Sync + 'static {
    /// What the method returns.
    type Future: Future<Output: IntoResult> + Send + 'a;

    /// Call the method.
    fn invoke(&self, controller: &'a C, ctx: Context<S>) -> Self::Future;
}

impl<'a, C: 'a, S: RouteSchema, F, Fut> Method<'a, C, S> for F
where
    F: Fn(&'a C, Context<S>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output: IntoResult> + Send + 'a,
{
    type Future = Fut;

    fn invoke(&self, controller: &'a C, ctx: Context<S>) -> Fut {
        self(controller, ctx)
    }
}

/// What answers a route: a method of a controller, as `OrderController::show`, or a
/// closure, as `async |ctx: Context| ctx.response.send("ok")`.
///
/// Every function that receives `ctx: Context` and returns `Result<Response>` is one.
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
///         ctx.response.send(json!({ "id": 7 }))
///     }
/// }
///
/// Route::get("/orders/:id", OrderController::show);
/// Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot answer a route",
    note = "a route takes a method of a controller, as `OrderController::show` with `async fn show(&self, ctx: Context) -> Result<Response>` and `#[controller]` on the struct, or a closure, as `async |ctx: Context| ctx.response.send(\"ok\")`"
)]
pub trait Handler<M>: Send + Sync + 'static {
    /// Answer the request.
    #[doc(hidden)]
    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<Response>>;

    /// The schema of the route, for the OpenAPI document and the answers.
    #[doc(hidden)]
    fn described() -> Described
    where
        Self: Sized;
}

/// What the [`RouteSchema`] of a handler says, without its type.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Described {
    pub(crate) parts: fn(&mut SchemaGenerator) -> Parts,
    pub(crate) answers: fn() -> &'static [Answer],
}

impl Described {
    fn of<S: RouteSchema>() -> Self {
        Self {
            parts: S::describe,
            answers: S::answers,
        }
    }
}

/// The mark of a method of a controller.
#[doc(hidden)]
pub struct ControllerMethod<C, S>(PhantomData<fn() -> (C, S)>);

/// The mark of a closure.
#[doc(hidden)]
pub struct Closure<S>(PhantomData<fn() -> S>);

impl<C: Service, S: RouteSchema, F> Handler<ControllerMethod<C, S>> for F
where
    F: for<'a> Method<'a, C, S>,
{
    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<Response>> {
        Box::pin(async move {
            let ctx = ctx.with_schema::<S>().await?;
            let controller = Ioc::get::<C>();

            self.invoke(&*controller, ctx).await.into_result()
        })
    }

    fn described() -> Described {
        Described::of::<S>()
    }
}

impl<S: RouteSchema, F, Fut> Handler<Closure<S>> for F
where
    F: Fn(Context<S>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output: IntoResult> + Send + 'static,
{
    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<Response>> {
        Box::pin(async move {
            let ctx = ctx.with_schema::<S>().await?;

            self(ctx).await.into_result()
        })
    }

    fn described() -> Described {
        Described::of::<S>()
    }
}

/// A [`Handler`] without its mark, so the routes keep them in one list.
pub(crate) trait Endpoint: Send + Sync {
    fn call(&self, ctx: Context) -> BoxFuture<Result<Response>>;
}

struct Typed<H, M> {
    handler: Arc<H>,
    mark: PhantomData<fn() -> M>,
}

impl<M: 'static, H: Handler<M>> Endpoint for Typed<H, M> {
    fn call(&self, ctx: Context) -> BoxFuture<Result<Response>> {
        H::call(Arc::clone(&self.handler), ctx)
    }
}

/// A handler without its type: what answers, its name for `Route::list()`, its schema,
/// and its type, to find the `///` of a method.
#[derive(Clone)]
pub(crate) struct Erased {
    pub(crate) endpoint: Arc<dyn Endpoint>,
    pub(crate) name: String,
    pub(crate) described: Described,
    pub(crate) id: TypeId,
}

/// Keep a handler.
pub(crate) fn erase<M: 'static, H: Handler<M>>(handler: H) -> Erased {
    let endpoint = Arc::new(Typed {
        handler: Arc::new(handler),
        mark: PhantomData,
    });

    Erased {
        endpoint,
        name: name_of::<H>(),
        described: H::described(),
        id: TypeId::of::<H>(),
    }
}

/// `OrderController::show` of `app::controllers::OrderController::show`, and `closure`.
pub(crate) fn name_of<H>() -> String {
    let name = type_name::<H>();

    if name.contains("{{closure}}") {
        return "closure".to_string();
    }

    let parts: Vec<&str> = name.split("::").collect();

    parts[parts.len().saturating_sub(2)..].join("::")
}

/// A method that `Route::resource()` turns into a route. `#[controller]` on an `impl`
/// writes them.
#[doc(hidden)]
pub struct Action {
    pub(crate) kind: RouteResourceType,
    pub(crate) name: &'static str,
    pub(crate) handler: Erased,
}

impl Action {
    /// The method of an action.
    #[doc(hidden)]
    pub fn new<M: 'static, H: Handler<M>>(
        kind: RouteResourceType,
        name: &'static str,
        handler: H,
    ) -> Self {
        Self {
            kind,
            name,
            handler: erase(handler),
        }
    }
}

/// A controller whose `impl` has `#[controller]`, so `Route::resource()` finds its
/// methods.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `#[controller]` on its `impl`",
    note = "write `#[controller]` on the `impl` that has `index`, `store`, `show`, `update` and `delete`, so `Route::resource()` finds them"
)]
pub trait ResourceController {
    /// The methods of the controller that answer a resource.
    fn actions() -> Vec<Action>;
}
