//! Who the person of a connection is, and how to take this person out.

use std::fmt::Display;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

use athenna_common::{Exception, Result};
use athenna_http::Context;

use super::owner;
use crate::WebSocket;

type Found = Pin<Box<dyn Future<Output = Result<Option<String>>> + Send>>;

type Identify = Arc<dyn Fn(Context) -> Found + Send + Sync>;

static IDENTIFY: RwLock<Option<Identify>> = RwLock::new(None);

fn declared() -> Option<Identify> {
    IDENTIFY
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The id of who asks to enter a channel, when the project says how to find it.
pub(crate) async fn user(ctx: &Context) -> Result<Option<String>> {
    match declared() {
        Some(identify) => identify(ctx.clone()).await,
        None => Ok(None),
    }
}

impl WebSocket {
    /// Say who the person of a connection is, so [`WebSocket::disconnect()`] finds it. It runs
    /// each time someone enters a private or a presence channel, after the middlewares and the
    /// `join`. Return `None` for a guest. A second call replaces the first.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<u64>("user_id").ok()));
    /// ```
    pub fn identify<T, F, Fut>(who: F)
    where
        T: Display,
        F: Fn(Context) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Option<T>>> + Send + 'static,
    {
        let identify: Identify = Arc::new(move |ctx| {
            let found = who(ctx);

            Box::pin(async move { Ok(found.await?.map(|id| id.to_string())) })
        });

        *IDENTIFY.write().unwrap_or_else(PoisonError::into_inner) = Some(identify);
    }

    /// Close every connection of a person, in all the browsers, as when you block an account.
    /// Take the access away first: the browsers connect again, and the middlewares and the
    /// `join` of each channel say again who may enter.
    ///
    /// The logout of a session needs no call: `ctx.session.invalidate()` closes the connections
    /// of its browser. A connection that is only in public channels has no person, and stays.
    ///
    /// # Errors
    ///
    /// Without [`WebSocket::identify()`], as nobody would be found, and without an `APP_KEY`. With
    /// many servers, when Redis does not answer: the connections of this server are closed, and
    /// the ones of the others close when Redis comes back.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// async fn block(user_id: u64) -> Result<()> {
    ///     // Save that the account is blocked first.
    ///     WebSocket::disconnect(user_id).await
    /// }
    /// ```
    pub async fn disconnect(user: impl Display + Send) -> Result<()> {
        if declared().is_none() {
            return Err(Exception::new(
                "The channels do not know who the person of a connection is.",
            )
            .code("E_CHANNEL_NOT_IDENTIFIED")
            .help("Say it with `WebSocket::identify()`, beside the channels."));
        }

        owner::disconnect(&user.to_string()).await
    }
}
