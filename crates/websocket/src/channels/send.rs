use std::sync::Arc;

use athenna_common::{Exception, Result};
use athenna_http::{Context, RouteSchema};
use serde::Serialize;

use super::member::Member;
use super::{Kind, cluster, hub, protocol, registry};
use crate::WebSocket;

/// The header with the connection of the browser that made a request.
const SOCKET_ID: &str = "x-socket-id";

impl WebSocket {
    /// The people in a channel, to send them an event. Any part of the application uses it:
    /// a controller, a service or a command that runs in the same program.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// WebSocket::channel("invoices.:id", async |_: Context| Ok(true));
    ///
    /// WebSocket::to("invoices.7").send("paid", json!({ "total": 42 })).await?;
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn to(channel: impl AsRef<str>) -> ChannelSender {
        ChannelSender::new(channel.as_ref())
    }
}

/// The people in a channel, from [`WebSocket::to()`] or
/// [`ChannelContext::others()`](crate::ChannelContext::others).
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// async fn tell(channel: ChannelSender) -> Result<()> {
///     channel.send("updated", json!({ "status": "paid" })).await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ChannelSender {
    name: String,
    except: Option<Arc<str>>,
}

impl ChannelSender {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            except: None,
        }
    }

    pub(crate) fn except_id(mut self, socket_id: &str) -> Self {
        self.except = Some(socket_id.into());
        self
    }

    /// Leave out the connection of the browser that made this request, which already knows
    /// what changed. It comes in the header `X-Socket-ID`, which the browser sends with
    /// `socket.id`. Without it, everyone receives the event.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// async fn pay(ctx: Context) -> Result<Response> {
    ///     WebSocket::to("orders.7").except(&ctx).send("paid", ()).await?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn except<S: RouteSchema>(self, ctx: &Context<S>) -> Self {
        match ctx.request.header(SOCKET_ID) {
            Some(socket_id) => self.except_id(socket_id),
            None => self,
        }
    }

    /// Send an event to who is in the channel now. It does not wait for the browsers to
    /// receive it, and nobody keeps it for who comes later.
    ///
    /// # Errors
    ///
    /// When no channel has this name, when the name of the event is one of the protocol, or
    /// when the value cannot be written as JSON. Redis down is not an error: it goes to the
    /// log, and the event reaches this server now and the others later.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// async fn paid(order: u64) -> Result<()> {
    ///     WebSocket::to(format!("orders.{order}")).send("paid", json!({ "total": 42 })).await
    /// }
    /// ```
    pub async fn send(&self, event: &str, value: impl Serialize + Send) -> Result<()> {
        if let Some(error) = protocol::reserved(event) {
            return Err(error);
        }

        let wire = self.wire()?;
        let cluster = cluster::current()?;
        let value = serde_json::to_value(value)?;
        let message = protocol::event(event, Some(&wire), &value);

        hub::publish(&wire, &message, self.except.as_deref());
        #[cfg(feature = "testing")]
        super::testing::record(&self.name, event, value);

        if let Some(cluster) = cluster {
            cluster
                .publish(&wire, &message, self.except.as_deref())
                .await;
        }

        Ok(())
    }

    /// Who is in a presence channel now, each person once.
    ///
    /// # Errors
    ///
    /// When no channel has this name, or when it is not a presence one. With many servers, when
    /// Redis does not answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// async fn is_empty(room: u64) -> Result<bool> {
    ///     Ok(WebSocket::to(format!("rooms.{room}")).members().await?.is_empty())
    /// }
    /// ```
    pub async fn members(&self) -> Result<Vec<Member>> {
        let wire = self.wire()?;

        if !wire.starts_with(Kind::Presence.prefix()) {
            return Err(Exception::new(format!(
                "The channel `{}` does not show who is in it.",
                self.name
            ))
            .code("E_CHANNEL_NOT_PRESENCE")
            .help("Declare it with `WebSocket::presence()`."));
        }

        match cluster::current()? {
            Some(cluster) => cluster.members(&wire).await,
            None => Ok(hub::members(&wire)),
        }
    }

    /// The name of the channel in the browser.
    fn wire(&self) -> Result<String> {
        let (channel, _) = registry::find(&self.name).ok_or_else(|| {
            Exception::new(format!("No channel has the name `{}`.", self.name))
                .code("E_CHANNEL_NOT_FOUND")
                .help("Declare it with `WebSocket::channel()` in the routes.")
        })?;

        Ok(channel.kind.wire(&self.name))
    }
}
