//! The method that says if a person may enter a channel.

use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;

use athenna_common::Result;
use athenna_http::Context;
use athenna_ioc::{Ioc, Service};

use super::member::Member;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What a person who asked to enter a channel receives.
pub(crate) enum Entry {
    Refused,
    Allowed(Option<Member>),
}

/// What the `join` of a channel returns: a `bool`, or an `Option<Member>` that also says who
/// the person is.
#[diagnostic::on_unimplemented(
    message = "a `join` cannot return `{Self}`",
    note = "return `Result<bool>`, or `Result<Option<Member>>` to say who the person is"
)]
pub trait JoinAnswer: Send + 'static {
    #[doc(hidden)]
    #[allow(private_interfaces, reason = "only Athenna calls it")]
    fn entry(self) -> Entry;
}

impl JoinAnswer for bool {
    #[allow(private_interfaces, reason = "only Athenna calls it")]
    fn entry(self) -> Entry {
        if self {
            Entry::Allowed(None)
        } else {
            Entry::Refused
        }
    }
}

impl JoinAnswer for Option<Member> {
    #[allow(private_interfaces, reason = "only Athenna calls it")]
    fn entry(self) -> Entry {
        self.map_or(Entry::Refused, |member| Entry::Allowed(Some(member)))
    }
}

/// A method of a controller that receives the context.
#[doc(hidden)]
pub trait JoinMethod<'a, C: 'a, A>: Send + Sync + 'static {
    /// What the method waits for.
    type Future: Future<Output = Result<A>> + Send + 'a;

    /// Call the method.
    fn invoke(&self, controller: &'a C, ctx: Context) -> Self::Future;
}

impl<'a, C: 'a, A, F, Fut> JoinMethod<'a, C, A> for F
where
    F: Fn(&'a C, Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<A>> + Send + 'a,
{
    type Future = Fut;

    fn invoke(&self, controller: &'a C, ctx: Context) -> Fut {
        self(controller, ctx)
    }
}

/// What says if a person may enter a channel: a method of a controller, as
/// `OrderChannel::join`, or a closure.
///
/// The middlewares of the channel already ran, so they said who the person is.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// #[controller]
/// pub struct OrderChannel;
///
/// impl OrderChannel {
///     pub async fn join(&self, ctx: Context) -> Result<bool> {
///         let order: u64 = ctx.request.param("id")?;
///
///         Ok(order == 7)
///     }
/// }
///
/// WebSocket::channel("orders.:id", OrderChannel::join);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot say who enters a channel",
    note = "a channel takes a method of a controller, as `OrderChannel::join` with `async fn join(&self, ctx: Context) -> Result<bool>` and `#[controller]` on the struct, or a closure, as `async |ctx: Context| Ok(true)`"
)]
pub trait JoinHandler<M>: Send + Sync + 'static {
    /// What the method returns.
    #[doc(hidden)]
    type Answer: JoinAnswer;

    /// Call the method.
    #[doc(hidden)]
    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<Self::Answer>>;
}

/// The mark of a method of a controller.
#[doc(hidden)]
pub struct JoinOfController<C, A>(PhantomData<fn() -> (C, A)>);

/// The mark of a closure.
#[doc(hidden)]
pub struct JoinOfClosure<A>(PhantomData<fn() -> A>);

impl<C: Service, A: JoinAnswer, F> JoinHandler<JoinOfController<C, A>> for F
where
    F: for<'a> JoinMethod<'a, C, A>,
{
    type Answer = A;

    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<A>> {
        Box::pin(async move { self.invoke(&*Ioc::get::<C>(), ctx).await })
    }
}

impl<A: JoinAnswer, F, Fut> JoinHandler<JoinOfClosure<A>> for F
where
    F: Fn(Context) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<A>> + Send + 'static,
{
    type Answer = A;

    fn call(self: Arc<Self>, ctx: Context) -> BoxFuture<Result<A>> {
        Box::pin(async move { self(ctx).await })
    }
}
