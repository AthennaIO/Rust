use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use athenna_common::{Result, json};
use athenna_config::Config;
use athenna_http::__private::upgrade;
use athenna_http::{
    BadRequestException, Context, ForbiddenException, IntoMiddleware, NotFoundException, RateLimit,
    Response, Route,
};

use super::join::{Entry, JoinAnswer, JoinHandler};
use super::member::Member;
use super::on::{MessageHandler, erase};
use super::owner::{self, Owner};
use super::registry::{self, Channel};
use super::{Kind, grant, identify, session};
use crate::{WebSocket, WebSocketConfig};

/// The messages that wait for a browser. Past them, the connection closes and the browser
/// connects again.
const WAITING: usize = 256;

static HAS_ENDPOINT: AtomicBool = AtomicBool::new(false);

impl WebSocket {
    /// Declare a private channel: a group of connections with a name, as `orders.:id`, whose
    /// parts have a dot between them. The `join` says if the person may enter, after the
    /// middlewares said who it is, as in any route.
    ///
    /// The browser asks to enter with a request of HTTP, so the middlewares, the session, a
    /// token and the limits of the routes work as always. In a group, the channel has the
    /// middlewares of the group, and not its prefix.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::channel("orders.:id", async |ctx: Context| {
    ///     let order: u64 = ctx.request.param("id")?;
    ///     let user = ctx.data.get::<u64>("user_id")?;
    ///
    ///     Ok(order == 7 && *user == 1)
    /// });
    /// ```
    pub fn channel<M: 'static, H: JoinHandler<M>>(name: &str, join: H) -> ChannelRoute {
        declare(name, Kind::Private, join)
    }

    /// Declare a channel that shows who is in it. The `join` returns the [`Member`] that the
    /// others see, or `None` to refuse the person.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::presence("rooms.:id", async |ctx: Context| {
    ///     let user = ctx.data.get::<u64>("user_id")?;
    ///
    ///     Ok(Some(Member::new(*user, json!({ "name": "Ana" }))))
    /// });
    /// ```
    pub fn presence<M: 'static, H: JoinHandler<M, Answer = Option<Member>>>(
        name: &str,
        join: H,
    ) -> ChannelRoute {
        declare(name, Kind::Presence, join)
    }

    /// Declare a channel that anyone may enter, as the news of a site. The browser does not
    /// ask to enter, so it has no `join` and no middleware, not even the ones of a group, and
    /// only the server sends in it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::public("news");
    /// ```
    pub fn public(name: &str) {
        upgrade::outside_groups(|| declare(name, Kind::Public, async |_: Context| Ok(true)));
    }
}

fn declare<M: 'static, H: JoinHandler<M>>(name: &str, kind: Kind, join: H) -> ChannelRoute {
    let path = Config::get::<WebSocketConfig>().path.clone();

    open_endpoint(&path);

    let channel = registry::add(name, kind);
    let join = Arc::new(join);
    // A public channel has the route too, so `route:list` shows it, and so the router finds
    // two channels with the same name.
    let route = Route::post(&format!("{path}/channels/{}", channel.pattern.path()), {
        let channel = Arc::clone(&channel);

        move |ctx: Context| {
            let channel = Arc::clone(&channel);
            let join = Arc::clone(&join);

            async move { enter(&channel, join, ctx).await }
        }
    });

    ChannelRoute {
        route: upgrade::rooted::<H>(route),
        channel,
    }
}

/// Add the route of the socket of the channels, once, out of the groups: entering a channel
/// is what the middlewares protect.
fn open_endpoint(path: &str) {
    if HAS_ENDPOINT.swap(true, Ordering::AcqRel) {
        return;
    }

    upgrade::on_session_change(owner::session_changed);
    upgrade::outside_groups(|| {
        // The key is of Pusher, to tell applications apart. Here there is only one.
        WebSocket::route(&format!("{path}/app/:key"), session::talk)
            .settings
            .change(|settings| settings.waiting = Some(WAITING));
    });
}

/// Answer a request to enter: run the `join`, and sign the entry of this connection.
async fn enter<M, H: JoinHandler<M>>(
    channel: &Channel,
    join: Arc<H>,
    ctx: Context,
) -> Result<Response> {
    let socket_id = ctx
        .request
        .payload::<String>("socket_id")?
        .filter(|id| is_socket_id(id))
        .ok_or_else(|| {
            BadRequestException::new("The request has no valid `socket_id`.")
                .code("E_CHANNEL_SOCKET_ID")
        })?;
    let name = channel
        .pattern
        .fill(|param| ctx.request.param(param).ok())
        .ok_or_else(|| {
            NotFoundException::new("No channel has this name.").code("E_CHANNEL_NOT_FOUND")
        })?;
    let Entry::Allowed(member) = join.call(ctx.clone()).await?.entry() else {
        return Err(
            ForbiddenException::new("You may not enter this channel.").code("E_CHANNEL_FORBIDDEN")
        );
    };
    let wire = channel.kind.wire(&name);
    let user = identify::user(&ctx).await?;
    // Without the middleware `session` there is none.
    let owner = Owner::new(user.as_deref(), ctx.session.id().ok().as_deref())?;
    let Some(member) = member else {
        let auth = grant::sign(&socket_id, &wire, "", &owner)?;

        return ctx.response.send(json!({ "auth": auth }));
    };
    let data = member.checked()?.to_json().to_string();
    let auth = grant::sign(&socket_id, &wire, &data, &owner)?;

    ctx.response
        .send(json!({ "auth": auth, "channel_data": data }))
}

fn is_socket_id(text: &str) -> bool {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|each| each.is_ascii_digit());

    text.split_once('.')
        .is_some_and(|(first, second)| is_number(first) && is_number(second))
}

/// A channel that [`WebSocket::channel()`] declared, to change its settings.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// WebSocket::channel("chats.:id", async |_: Context| Ok(true))
///     .rate_limit(RateLimit::per_minute(60))
///     .whispers();
/// ```
#[derive(Clone)]
pub struct ChannelRoute {
    route: Route,
    channel: Arc<Channel>,
}

impl ChannelRoute {
    /// Run a middleware before the `join`, by its name or by its value, as in a route.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::channel("carts.:id", async |_: Context| Ok(true)).middleware("session");
    /// ```
    pub fn middleware<K>(mut self, middleware: impl IntoMiddleware<K>) -> Self {
        self.route = self.route.middleware(middleware);
        self
    }

    /// Limit how often a person may ask to enter.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::channel("polls.:id", async |_: Context| Ok(true))
    ///     .rate_limit(RateLimit::per_minute(30));
    /// ```
    pub fn rate_limit(mut self, limit: RateLimit) -> Self {
        self.route = self.route.rate_limit(limit);
        self
    }

    /// Receive a message that a browser sends in the channel, as `channel.send('move', data)`.
    /// Only who is in the channel sends one, and one connection is heard in order.
    ///
    /// An error goes to the handler of errors, and the browser that waits for an answer
    /// receives what a route would show of it. The connection stays open.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::channel("games.:id", async |_: Context| Ok(true))
    ///     .on("move", async |ctx: ChannelContext| {
    ///         ctx.others().send("moved", ctx.json::<Value>()?).await
    ///     });
    /// ```
    pub fn on<M: 'static, H: MessageHandler<M>>(self, event: &str, handler: H) -> Self {
        self.channel.handle(event, erase(handler));
        self
    }

    /// Let the browsers send messages to each other, as "typing…", without a method. The
    /// server does not check them, so a browser never trusts what is in one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::channel("talks.:id", async |_: Context| Ok(true)).whispers();
    /// ```
    pub fn whispers(self) -> Self {
        self.channel.allow_whispers();
        self
    }
}

impl Debug for ChannelRoute {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChannelRoute")
            .field("name", &self.channel.pattern.text())
            .field("kind", &self.channel.kind)
            .finish_non_exhaustive()
    }
}
