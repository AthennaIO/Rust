//! The channels in the tests of a project, in memory.

use std::future::Future;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use athenna_common::{Value, json};
use athenna_config::Config;
use athenna_http::{TestRequest, TestResponse};
use serde::Serialize;

use super::session::CONNECT_AGAIN;
use super::{Kind, registry};
use crate::{SocketRequest, TestSocket, WebSocket, WebSocketConfig};

/// How long a message has to come.
const SOON: Duration = Duration::from_secs(5);

/// How long to wait before it is sure that no message comes.
const QUIET: Duration = Duration::from_millis(100);

/// What was sent to the channels: the name, the event and the data.
static SENT: Mutex<Vec<(String, String, Value)>> = Mutex::new(Vec::new());

pub(crate) fn record(channel: &str, event: &str, data: Value) {
    SENT.lock().unwrap_or_else(PoisonError::into_inner).push((
        channel.to_string(),
        event.to_string(),
        data,
    ));
}

fn sent(channel: &str, event: &str) -> Vec<Value> {
    SENT.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|(name, each, _)| name == channel && each == event)
        .map(|(_, _, data)| data.clone())
        .collect()
}

impl WebSocket {
    /// Assert that an event was sent to a channel, also with nobody in it.
    ///
    /// # Panics
    ///
    /// When it was not sent.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// WebSocket::public("alerts");
    /// WebSocket::to("alerts").send("rain", json!({ "city": "Lima" })).await?;
    ///
    /// WebSocket::assert_sent("alerts", "rain", json!({ "city": "Lima" }));
    /// WebSocket::assert_not_sent("alerts", "snow");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    #[track_caller]
    pub fn assert_sent(channel: &str, event: &str, data: impl Serialize) {
        let data = json!(data);
        let sent = sent(channel, event);

        assert!(
            sent.contains(&data),
            "expected `{event}` in the channel `{channel}` with {data}, but it was sent with {sent:?}"
        );
    }

    /// Assert that an event was not sent to a channel.
    ///
    /// # Panics
    ///
    /// When it was sent.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::prelude::*;
    ///
    /// WebSocket::assert_not_sent("orders.7", "paid");
    /// ```
    #[track_caller]
    pub fn assert_not_sent(channel: &str, event: &str) {
        let sent = sent(channel, event);

        assert!(
            sent.is_empty(),
            "expected no `{event}` in the channel `{channel}`, but it was sent with {sent:?}"
        );
    }
}

/// Enter a channel in a test, with the token and the cookies of a [`TestRequest`].
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
/// WebSocket::channel("orders.:id", async |ctx: Context| {
///     Ok(ctx.request.header("authorization") == Some("Bearer token"))
/// });
///
/// let mut order = TestRequest::new().authorize("Bearer token").join("orders.7").await;
///
/// WebSocket::to("orders.7").send("paid", json!({ "total": 42 })).await?;
/// order.assert_receives("paid", json!({ "total": 42 })).await;
///
/// TestRequest::new().join("orders.7").await.assert_refused(403);
/// # Ok(())
/// # }
/// ```
pub trait ChannelRequest {
    /// Open a connection and enter the channel, as the browser does.
    ///
    /// # Panics
    ///
    /// When no channel has the name, or when the connection does not open.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_http::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// # async fn run() {
    /// let order = TestRequest::new().join("orders.7").await;
    ///
    /// order.assert_joined();
    /// # }
    /// ```
    fn join(&self, channel: &str) -> impl Future<Output = TestChannel> + Send;
}

impl ChannelRequest for TestRequest {
    #[allow(clippy::panic, reason = "a helper of a test")]
    async fn join(&self, channel: &str) -> TestChannel {
        let Some((found, _)) = registry::find(channel) else {
            panic!("no channel has the name `{channel}`");
        };
        let path = Config::get::<WebSocketConfig>().path.clone();
        let wire = found.kind.wire(channel);
        let mut socket = self.get(&format!("{path}/app/test")).websocket().await;
        let established = next(&mut socket).await;
        let id = established["data"]["socket_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // The browser enters a public channel without asking.
        let response = if found.kind == Kind::Public {
            None
        } else {
            let request = self
                .post(&format!("{path}/channels/{}", channel.replace('.', "/")))
                .body(json!({ "socket_id": id }));

            Some(request.await)
        };
        let mut channel = TestChannel {
            id,
            is_presence: found.kind == Kind::Presence,
            wire,
            socket,
            response,
            state: Value::Null,
        };

        let grant = match &channel.response {
            None => Some(json!({})),
            Some(response) => (response.status() == 200).then(|| response.json()),
        };

        if let Some(grant) = grant {
            channel.subscribe(grant).await;
        }

        channel
    }
}

/// A channel that a test entered, from [`ChannelRequest::join()`].
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// # async fn run() {
/// let mut board = TestRequest::new().join("boards.7").await;
///
/// board.send("move", json!({ "x": 10 })).await;
/// board.assert_receives("moved", json!({ "x": 10 })).await;
/// # }
/// ```
#[derive(Debug)]
pub struct TestChannel {
    id: String,
    wire: String,
    is_presence: bool,
    socket: TestSocket,
    /// The answer to the request to enter, which a public channel does not have.
    response: Option<TestResponse>,
    state: Value,
}

impl TestChannel {
    #[allow(clippy::panic, reason = "a helper of a test")]
    async fn subscribe(&mut self, mut data: Value) {
        data["channel"] = self.wire.clone().into();
        self.write(json!({ "event": "pusher:subscribe", "data": data }))
            .await;

        let answer = next(&mut self.socket).await;

        assert!(
            answer["event"] == "pusher_internal:subscription_succeeded",
            "the channel was refused: {answer}"
        );
        self.state = answer["data"].clone();
    }

    #[allow(clippy::panic, reason = "a helper of a test")]
    async fn write(&mut self, message: Value) {
        if let Err(error) = self.socket.send(message).await {
            panic!("the message was not sent: {error}");
        }
    }

    /// The `X-Socket-ID` of the connection, for `.except(&ctx)`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// let request = TestRequest::new();
    /// let order = request.join("orders.7").await;
    ///
    /// request.post("/orders/7/pay").header("X-Socket-ID", order.id()).await;
    /// # }
    /// ```
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Assert that the person entered the channel.
    ///
    /// # Panics
    ///
    /// When the channel refused the person.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// TestRequest::new().join("orders.7").await.assert_joined();
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_joined(&self) -> &Self {
        if let Some(response) = &self.response {
            response.assert_status_code(200);
        }

        self
    }

    /// Assert that a middleware or the `join` refused the person, with this status.
    ///
    /// # Panics
    ///
    /// When the status is another one, or when the channel is public.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// TestRequest::new().join("orders.8").await.assert_refused(403);
    /// # }
    /// ```
    #[track_caller]
    #[allow(clippy::panic, reason = "an assert of a test")]
    pub fn assert_refused(&self, status: u16) -> &Self {
        match &self.response {
            Some(response) => response.assert_status_code(status),
            None => panic!("{} is public, so it refuses nobody", self.wire),
        };
        self
    }

    /// Assert that the presence channel had these people when the test entered, by their ids.
    ///
    /// # Panics
    ///
    /// When it had others, or when the channel does not show who is in it.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// TestRequest::new().join("rooms.3").await.assert_members(&["1", "7"]);
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_members(&self, ids: &[&str]) -> &Self {
        assert!(self.is_presence, "{} does not show its members", self.wire);
        assert_eq!(self.state["presence"]["ids"], json!(ids));
        self
    }

    /// Assert that the next message is this event with this data.
    ///
    /// # Panics
    ///
    /// When it is another one, or when none comes in 5 seconds.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// let mut order = TestRequest::new().join("orders.7").await;
    ///
    /// order.assert_receives("paid", json!({ "total": 42 })).await;
    /// # }
    /// ```
    pub async fn assert_receives(&mut self, event: &str, data: impl Serialize) -> &mut Self {
        let message = next(&mut self.socket).await;
        let expected = json!({ "event": event, "channel": self.wire, "data": data });

        assert_eq!(message, expected, "another message came");
        self
    }

    /// Assert that no message comes, waiting 100 milliseconds.
    ///
    /// # Panics
    ///
    /// When one comes.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// let mut order = TestRequest::new().join("orders.7").await;
    ///
    /// order.assert_receives_nothing().await;
    /// # }
    /// ```
    pub async fn assert_receives_nothing(&mut self) -> &mut Self {
        let message = tokio::time::timeout(QUIET, next(&mut self.socket)).await;

        assert!(message.is_err(), "expected nothing, but {message:?} came");
        self
    }

    /// Check that the server closed the connection, as after [`WebSocket::disconnect()`] or a
    /// logout. The messages that came before it are left out.
    ///
    /// # Panics
    ///
    /// When it is still open after 5 seconds, or closed for another reason.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::TestChannel;
    ///
    /// async fn check(mut order: TestChannel) {
    ///     order.assert_disconnected().await;
    /// }
    /// ```
    pub async fn assert_disconnected(&mut self) -> &mut Self {
        let closed = tokio::time::timeout(SOON, async {
            while let Ok(Some(_)) = self.socket.receive().await {}
        })
        .await;

        assert!(closed.is_ok(), "the connection is still open");
        assert_eq!(self.socket.close_code(), Some(CONNECT_AGAIN));
        self
    }

    /// Send a message in the channel, as `channel.send()` of the browser.
    ///
    /// # Panics
    ///
    /// When the connection ended.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// let mut board = TestRequest::new().join("boards.7").await;
    ///
    /// board.send("move", json!({ "x": 10 })).await;
    /// # }
    /// ```
    pub async fn send(&mut self, event: &str, data: impl Serialize) -> &mut Self {
        let event = format!("client-{event}");

        self.write(json!({ "event": event, "channel": self.wire, "data": data }))
            .await;
        self
    }

    /// Send a message and give the answer, as `channel.request()` of the browser: `data` with
    /// what the method returned, or `error` with its error.
    ///
    /// # Panics
    ///
    /// When the next message is not the answer.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_http::prelude::*;
    /// # use athenna_websocket::prelude::*;
    /// # async fn run() {
    /// let mut board = TestRequest::new().join("boards.7").await;
    /// let answer = board.request("move", json!({ "x": "a" })).await;
    ///
    /// assert_eq!(answer["error"]["status"], 422);
    /// # }
    /// ```
    pub async fn request(&mut self, event: &str, data: impl Serialize) -> Value {
        let event = format!("client-{event}");

        self.write(json!({ "event": event, "channel": self.wire, "data": data, "id": 1 }))
            .await;

        let answer = next(&mut self.socket).await;

        assert_eq!(answer["event"], "athenna:reply", "another message came");
        answer["data"].clone()
    }
}

/// The next message, with its data read from the text that has it.
#[allow(clippy::panic, reason = "a helper of a test")]
async fn next(socket: &mut TestSocket) -> Value {
    let message = match tokio::time::timeout(SOON, socket.receive()).await {
        Ok(Ok(Some(message))) => message,
        Ok(_) => panic!("the connection closed with {:?}", socket.close_code()),
        Err(_) => panic!("no message came in {SOON:?}"),
    };
    let mut message: Value = message.json().unwrap_or_default();

    if let Some(data) = message["data"].as_str() {
        message["data"] = serde_json::from_str(data).unwrap_or_default();
    }

    message
}
