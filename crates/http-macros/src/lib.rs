//! The macros of [athenna-http](https://docs.rs/athenna-http).
//!
//! Do not install this crate alone: `athenna-http` brings it, with `#[controller]`,
//! `#[middleware]`, `#[interceptor]`, `#[terminator]` and `#[derive(RouteSchema)]`.

mod component;
mod controller;
mod krate;
mod schema;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Make a struct a controller, whose methods answer the routes.
///
/// A controller is a service of the container, so its fields with `Inject<T>` and
/// `#[value("key")]` are filled for it. Each request receives a new controller;
/// `#[controller(singleton)]` shares one with every request.
///
/// On the `impl`, it tells `Route::resource()` which of `index`, `store`, `show`, `update`
/// and `delete` the controller has.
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
///         ctx.response.send(json!([{ "id": 1 }]))
///     }
///
///     pub async fn show(&self, ctx: Context) -> Result<Response> {
///         let id: u64 = ctx.request.param("id")?;
///
///         ctx.response.send(json!({ "id": id }))
///     }
/// }
///
/// Route::resource::<OrderController>("orders"); // GET /orders and GET /orders/:id
/// Route::get("/orders/:id/receipt", OrderController::show);
/// ```
#[proc_macro_attribute]
pub fn controller(attribute: TokenStream, item: TokenStream) -> TokenStream {
    controller::expand(attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Make a struct a middleware, that a route finds by its name.
///
/// The struct is a service of the container, new for each request unless `singleton`,
/// and implements [`Middleware`](../athenna_http/trait.Middleware.html). Its name is the
/// one of the struct in snake case, as `auth_middleware`, unless `name = "auth"` gives
/// another. `global` runs it in every request, even one without a route; the globals run
/// in the order of their names, and a route does not name them. It runs before the method,
/// or around it with `ctx.next().await`.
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
///         if ctx.request.header("authorization").is_none() {
///             return Err(UnauthorizedException::new("Send a token."));
///         }
///
///         Ok(())
///     }
/// }
///
/// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware("auth");
/// ```
#[proc_macro_attribute]
pub fn middleware(attribute: TokenStream, item: TokenStream) -> TokenStream {
    component::expand(component::Kind::Middleware, attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Make a struct an interceptor, that a route finds by its name.
///
/// It takes `name = "..."`, `global` and `singleton`, as `#[middleware]`, and the struct
/// implements [`Interceptor`](../athenna_http/trait.Interceptor.html).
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
///         Ok(json!({ "data": ctx.response.body() }))
///     }
/// }
///
/// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).interceptor("envelope");
/// ```
#[proc_macro_attribute]
pub fn interceptor(attribute: TokenStream, item: TokenStream) -> TokenStream {
    component::expand(component::Kind::Interceptor, attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Make a struct a terminator, that a route finds by its name.
///
/// It takes `name = "..."`, `global` and `singleton`, as `#[middleware]`, and the struct
/// implements [`Terminator`](../athenna_http/trait.Terminator.html).
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_logger::Log;
///
/// #[terminator(name = "audit")]
/// pub struct Audit;
///
/// impl Terminator for Audit {
///     async fn terminate(&self, ctx: Context) -> Result<()> {
///         Log::info(format!("answered {}", ctx.response.status_code()));
///
///         Ok(())
///     }
/// }
///
/// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).terminator("audit");
/// ```
#[proc_macro_attribute]
pub fn terminator(attribute: TokenStream, item: TokenStream) -> TokenStream {
    component::expand(component::Kind::Terminator, attribute.into(), item.into())
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Describe what a route expects of a request and what it answers.
///
/// The fields are the parts of the request that the route validates: `params`, `query`,
/// `body` and `headers`, each one a type with `#[derive(Validate)]`. A part without a field
/// stays JSON. The parts are validated after the middlewares and before the method, and
/// every problem of every part comes in one 422, each one with the part in `in`.
///
/// `#[response(status, body = Type)]` says what the route answers with a status: `201`, a
/// range as `"2xx"`, or `default`. The OpenAPI document shows it, and `send()` passes the body
/// through the schema of the type: the fields that it does not have stay out, and a body
/// that does not fit it is sent as it is. Without a type, as `#[response(404)]`, a status
/// of error answers the body of an error and another one answers no body.
/// `description = ".."` says what the answer means.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_validator::prelude::*;
/// use serde::Serialize;
///
/// #[derive(Debug, Validate)]
/// pub struct UserParams {
///     pub id: u64,
/// }
///
/// /// A user, as everybody may see it.
/// #[derive(Serialize, Schema)]
/// pub struct PublicUser {
///     pub id: u64,
///     pub name: String,
/// }
///
/// #[derive(RouteSchema)]
/// #[response(200, body = PublicUser)]
/// #[response(404, description = "There is no user with this id.")]
/// pub struct ShowUser {
///     params: UserParams,
/// }
///
/// async fn show(ctx: Context<ShowUser>) -> Result<Response> {
///     let id = ctx.request.params().id;
///
///     // `password_hash` stays out: `PublicUser` does not have it.
///     ctx.response.send(json!({ "id": id, "name": "Ana", "password_hash": "..." }))
/// }
///
/// Route::get("/users/:id", show);
/// ```
///
/// The type of an answer goes after `body =`:
///
/// ```compile_fail
/// use athenna_http::prelude::*;
/// use athenna_validator::prelude::*;
/// use serde::Serialize;
///
/// #[derive(Serialize, Schema)]
/// pub struct PublicUser {
///     pub name: String,
/// }
///
/// #[derive(RouteSchema)]
/// #[response(200, PublicUser)] // `body = PublicUser`
/// pub struct ShowUser;
/// ```
///
/// A field is one of the parts:
///
/// ```compile_fail
/// use athenna_http::prelude::*;
/// use athenna_validator::prelude::*;
///
/// #[derive(Debug, Validate)]
/// pub struct NewUser {
///     pub name: String,
/// }
///
/// #[derive(RouteSchema)]
/// pub struct StoreUser {
///     user: NewUser, // `body: NewUser`
/// }
/// ```
#[proc_macro_derive(RouteSchema, attributes(response))]
pub fn derive_route_schema(item: TokenStream) -> TokenStream {
    schema::derive(&parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
