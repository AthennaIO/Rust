use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;

use athenna_common::Result;
use athenna_http::{Context, RouteSchema};
use athenna_ioc::{Ioc, Service};

use crate::Socket;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A method of a controller that receives the context and the socket.
#[doc(hidden)]
pub trait SocketMethod<'a, C: 'a, S: RouteSchema>: Send + Sync + 'static {
    /// What the method waits for.
    type Future: Future<Output = Result<()>> + Send + 'a;

    /// Call the method.
    fn invoke(&self, controller: &'a C, ctx: Context<S>, socket: Socket) -> Self::Future;
}

impl<'a, C: 'a, S: RouteSchema, F, Fut> SocketMethod<'a, C, S> for F
where
    F: Fn(&'a C, Context<S>, Socket) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'a,
{
    type Future = Fut;

    fn invoke(&self, controller: &'a C, ctx: Context<S>, socket: Socket) -> Fut {
        self(controller, ctx, socket)
    }
}

/// What answers a [`WebSocket::route()`](crate::WebSocket::route): a method of a controller,
/// as `OrderSocket::live`, or a closure.
///
/// Every function that receives `ctx: Context` and `socket: Socket` and returns `Result<()>`
/// is one.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// #[controller]
/// pub struct EchoSocket;
///
/// impl EchoSocket {
///     pub async fn echo(&self, _: Context, mut socket: Socket) -> Result<()> {
///         while let Some(message) = socket.receive().await? {
///             socket.send(message.text()?).await?;
///         }
///
///         Ok(())
///     }
/// }
///
/// WebSocket::route("/echo", EchoSocket::echo);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot answer a WebSocket",
    note = "a route of a WebSocket takes a method of a controller, as `EchoSocket::echo` with `async fn echo(&self, ctx: Context, mut socket: Socket) -> Result<()>` and `#[controller]` on the struct, or a closure, as `async |ctx: Context, mut socket: Socket| Ok(())`"
)]
pub trait SocketHandler<M>: Send + Sync + 'static {
    /// The schema of the request that opens the connection.
    #[doc(hidden)]
    type Schema: RouteSchema;

    /// Talk with the client, until the connection ends.
    #[doc(hidden)]
    fn call(self: Arc<Self>, ctx: Context<Self::Schema>, socket: Socket) -> BoxFuture<Result<()>>;
}

/// The mark of a method of a controller.
#[doc(hidden)]
pub struct OfController<C, S>(PhantomData<fn() -> (C, S)>);

/// The mark of a closure.
#[doc(hidden)]
pub struct OfClosure<S>(PhantomData<fn() -> S>);

impl<C: Service, S: RouteSchema, F> SocketHandler<OfController<C, S>> for F
where
    F: for<'a> SocketMethod<'a, C, S>,
{
    type Schema = S;

    fn call(self: Arc<Self>, ctx: Context<S>, socket: Socket) -> BoxFuture<Result<()>> {
        Box::pin(async move {
            let controller = Ioc::get::<C>();

            self.invoke(&*controller, ctx, socket).await
        })
    }
}

impl<S: RouteSchema, F, Fut> SocketHandler<OfClosure<S>> for F
where
    F: Fn(Context<S>, Socket) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    type Schema = S;

    fn call(self: Arc<Self>, ctx: Context<S>, socket: Socket) -> BoxFuture<Result<()>> {
        Box::pin(async move { self(ctx, socket).await })
    }
}
