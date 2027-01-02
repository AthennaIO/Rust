//! The method that receives a message that the browser sent in a channel.

use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;

use athenna_common::{Result, Value};
use athenna_ioc::{Ioc, Service};
#[cfg(feature = "validator")]
use athenna_validator::Validate;
use serde::Serialize;

use super::context::ChannelContext;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// A handler without its types, as the channel keeps it.
pub(crate) type Erased = Arc<dyn Fn(ChannelContext) -> BoxFuture<Result<Value>> + Send + Sync>;

pub(crate) fn erase<M: 'static, H: MessageHandler<M>>(handler: H) -> Erased {
    let handler = Arc::new(handler);

    Arc::new(move |ctx| Arc::clone(&handler).call(ctx))
}

/// A method of a controller that receives the message.
#[doc(hidden)]
pub trait MessageMethod<'a, C: 'a, R>: Send + Sync + 'static {
    /// What the method waits for.
    type Future: Future<Output = Result<R>> + Send + 'a;

    /// Call the method.
    fn invoke(&self, controller: &'a C, ctx: ChannelContext) -> Self::Future;
}

impl<'a, C: 'a, R, F, Fut> MessageMethod<'a, C, R> for F
where
    F: Fn(&'a C, ChannelContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R>> + Send + 'a,
{
    type Future = Fut;

    fn invoke(&self, controller: &'a C, ctx: ChannelContext) -> Fut {
        self(controller, ctx)
    }
}

/// A method of a controller that receives the message and its data, already validated.
#[cfg(feature = "validator")]
#[doc(hidden)]
pub trait DataMethod<'a, C: 'a, T, R>: Send + Sync + 'static {
    /// What the method waits for.
    type Future: Future<Output = Result<R>> + Send + 'a;

    /// Call the method.
    fn invoke(&self, controller: &'a C, ctx: ChannelContext, data: T) -> Self::Future;
}

#[cfg(feature = "validator")]
impl<'a, C: 'a, T, R, F, Fut> DataMethod<'a, C, T, R> for F
where
    F: Fn(&'a C, ChannelContext, T) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R>> + Send + 'a,
{
    type Future = Fut;

    fn invoke(&self, controller: &'a C, ctx: ChannelContext, data: T) -> Fut {
        self(controller, ctx, data)
    }
}

/// What receives a message of [`ChannelRoute::on()`](crate::ChannelRoute::on): a method of a
/// controller, as `BoardChannel::moved`, or a closure.
///
/// It takes the [`ChannelContext`], and, with the feature `validator`, a struct with
/// `#[derive(Validate)]` after it, which is checked before the method. What it returns goes
/// back to a browser that asked for an answer.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// #[controller]
/// pub struct BoardChannel;
///
/// impl BoardChannel {
///     pub async fn join(&self, _: Context) -> Result<bool> {
///         Ok(true)
///     }
///
///     pub async fn moved(&self, ctx: ChannelContext) -> Result<()> {
///         ctx.others().send("moved", ctx.json::<Value>()?).await
///     }
/// }
///
/// WebSocket::channel("boards.:id", BoardChannel::join).on("move", BoardChannel::moved);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot receive a message of a channel",
    note = "`.on()` takes a method of a controller, as `BoardChannel::moved` with `async fn moved(&self, ctx: ChannelContext) -> Result<()>` and `#[controller]` on the struct, or a closure; a second argument is a struct with `#[derive(Validate)]`, with the feature `validator`"
)]
pub trait MessageHandler<M>: Send + Sync + 'static {
    /// Call the method, and give the JSON of what it returned.
    #[doc(hidden)]
    fn call(self: Arc<Self>, ctx: ChannelContext) -> BoxFuture<Result<Value>>;
}

/// The mark of a method of a controller.
#[doc(hidden)]
pub struct OnOfController<C, R>(PhantomData<fn() -> (C, R)>);

/// The mark of a closure.
#[doc(hidden)]
pub struct OnOfClosure<R>(PhantomData<fn() -> R>);

/// The mark of a method of a controller that receives the data.
#[cfg(feature = "validator")]
#[doc(hidden)]
pub struct DataOfController<C, T, R>(PhantomData<(C, T, R)>);

/// The mark of a closure that receives the data.
#[cfg(feature = "validator")]
#[doc(hidden)]
pub struct DataOfClosure<T, R>(PhantomData<fn() -> (T, R)>);

impl<C: Service, R: Serialize + Send + 'static, F> MessageHandler<OnOfController<C, R>> for F
where
    F: for<'a> MessageMethod<'a, C, R>,
{
    fn call(self: Arc<Self>, ctx: ChannelContext) -> BoxFuture<Result<Value>> {
        Box::pin(async move { written(self.invoke(&*Ioc::get::<C>(), ctx).await?) })
    }
}

impl<R: Serialize + Send + 'static, F, Fut> MessageHandler<OnOfClosure<R>> for F
where
    F: Fn(ChannelContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R>> + Send + 'static,
{
    fn call(self: Arc<Self>, ctx: ChannelContext) -> BoxFuture<Result<Value>> {
        Box::pin(async move { written(self(ctx).await?) })
    }
}

#[cfg(feature = "validator")]
impl<C, T, R, F> MessageHandler<DataOfController<C, T, R>> for F
where
    C: Service,
    T: Validate + 'static,
    R: Serialize + Send + 'static,
    F: for<'a> DataMethod<'a, C, T, R>,
{
    fn call(self: Arc<Self>, ctx: ChannelContext) -> BoxFuture<Result<Value>> {
        Box::pin(async move {
            let data = T::validate(ctx.data()).await?;

            written(self.invoke(&*Ioc::get::<C>(), ctx, data).await?)
        })
    }
}

#[cfg(feature = "validator")]
impl<T, R, F, Fut> MessageHandler<DataOfClosure<T, R>> for F
where
    T: Validate + 'static,
    R: Serialize + Send + 'static,
    F: Fn(ChannelContext, T) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R>> + Send + 'static,
{
    fn call(self: Arc<Self>, ctx: ChannelContext) -> BoxFuture<Result<Value>> {
        Box::pin(async move {
            let data = T::validate(ctx.data()).await?;

            written(self(ctx, data).await?)
        })
    }
}

fn written(value: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(value)?)
}
