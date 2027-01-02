use std::str::FromStr;
use std::sync::Arc;

use athenna_common::{Result, Value};
use athenna_http::BadRequestException;
use serde::de::DeserializeOwned;

use super::member::Member;
use super::pattern::Params;
use super::send::ChannelSender;

/// What does not change while a connection is in a channel.
#[derive(Debug)]
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) params: Params,
    pub(crate) member: Option<Member>,
    pub(crate) socket_id: Arc<str>,
}

/// A message that the browser sent in a channel, for the method of
/// [`ChannelRoute::on()`](crate::ChannelRoute::on).
///
/// There is no request here, so it has no headers, no cookies and no session: the
/// middlewares and the `join` ran when the person entered. A method that must know if the
/// person still may write asks the database again.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// async fn moved(ctx: ChannelContext) -> Result<()> {
///     let board: u64 = ctx.param("id")?;
///     let position: Value = ctx.json()?;
///
///     ctx.others().send("moved", json!({ "board": board, "to": position })).await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ChannelContext {
    place: Arc<Place>,
    data: Arc<Value>,
}

impl ChannelContext {
    pub(crate) fn new(place: Arc<Place>, data: Value) -> Self {
        Self {
            place,
            data: Arc::new(data),
        }
    }

    #[cfg(feature = "validator")]
    pub(crate) fn data(&self) -> Value {
        self.data.as_ref().clone()
    }

    /// The name of the channel, as `orders.7`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<String> {
    ///     Ok(ctx.name().to_string())
    /// }
    /// ```
    pub fn name(&self) -> &str {
        &self.place.name
    }

    /// A parameter of the name of the channel, as the `id` of `orders.:id`.
    ///
    /// # Errors
    ///
    /// A 400 when the channel has no such parameter, or when it does not convert to the type.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<u64> {
    ///     ctx.param("id")
    /// }
    /// ```
    pub fn param<T: FromStr>(&self, name: &str) -> Result<T> {
        self.place
            .params
            .iter()
            .find(|(each, _)| each == name)
            .and_then(|(_, value)| value.parse().ok())
            .ok_or_else(|| {
                BadRequestException::new(format!(
                    "The parameter `{name}` of the channel is missing or not valid."
                ))
                .code("E_CHANNEL_PARAMETER")
            })
    }

    /// Who sent the message, when the `join` of the channel returned a [`Member`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<Option<String>> {
    ///     Ok(ctx.member().map(|member| member.id().to_string()))
    /// }
    /// ```
    pub fn member(&self) -> Option<&Member> {
        self.place.member.as_ref()
    }

    /// The data of the message, as a type of the project.
    ///
    /// # Errors
    ///
    /// A 400 when the data does not have the fields of the type.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<Value> {
    ///     ctx.json()
    /// }
    /// ```
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        T::deserialize(self.data.as_ref()).map_err(|_| {
            BadRequestException::new("The message does not have the expected fields.")
                .code("E_CHANNEL_MESSAGE")
        })
    }

    /// Everyone in the channel, with who sent the message.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<()> {
    ///     ctx.everyone().send("moved", json!({ "x": 10 })).await
    /// }
    /// ```
    pub fn everyone(&self) -> ChannelSender {
        ChannelSender::new(&self.place.name)
    }

    /// Everyone in the channel but the connection that sent the message.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// async fn moved(ctx: ChannelContext) -> Result<()> {
    ///     ctx.others().send("moved", json!({ "x": 10 })).await
    /// }
    /// ```
    pub fn others(&self) -> ChannelSender {
        ChannelSender::new(&self.place.name).except_id(&self.place.socket_id)
    }
}
