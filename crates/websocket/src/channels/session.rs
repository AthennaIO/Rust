//! The conversation with one browser: it enters channels, leaves them and sends messages.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use athenna_common::{Exception, Result, Value};
use athenna_config::Config;
use athenna_http::__private::upgrade;
use athenna_http::{BadRequestException, Context, ForbiddenException};
use serde::de::DeserializeOwned;

use super::cluster::{self, Cluster};
use super::connection::{Connection, End};
use super::context::{ChannelContext, Place};
use super::hub;
use super::member::Member;
use super::owner::{self, Owner};
use super::protocol::{self, CLIENT, Incoming, Subscription};
use super::registry::{self, Channel};
use super::{Kind, grant};
use crate::{Message, Socket, WebSocketConfig};

/// The code of Pusher that tells the browser to connect again at once.
pub(crate) const CONNECT_AGAIN: u16 = 4200;

/// Talk with a browser until the connection ends.
pub(crate) async fn talk(ctx: Context, mut socket: Socket) -> Result<()> {
    let config = Config::get::<WebSocketConfig>();
    let cluster = cluster::current()?;

    if let Some(cluster) = &cluster {
        cluster.listen().await;
    }

    let mut session = Session {
        connection: Connection::open(socket.sender())?,
        cluster: cluster.clone(),
        joined: HashMap::new(),
        max_channels: config.max_channels,
        rate: Rate::new(config.max_messages_per_second),
        ctx,
    };
    let ending = converse(&mut session, &mut socket).await;

    // Out of the channels before the close, which may take a while.
    drop(session);

    if let Some(cluster) = cluster {
        cluster.flush().await;
    }

    if ending?.is_some() {
        socket.close_with(CONNECT_AGAIN, "").await?;
    }

    Ok(())
}

/// Receive the messages of the browser until it goes, or until the server has to close.
async fn converse(session: &mut Session, socket: &mut Socket) -> Result<Option<End>> {
    let established = protocol::established(&session.connection.id);

    session.send(established).await?;

    loop {
        let message = tokio::select! {
            // First, so no other message of who was disconnected is read.
            biased;
            end = session.connection.ended() => {
                if end == End::Slow {
                    session.fail(too_slow()).await;
                }

                return Ok(Some(end));
            }
            message = socket.receive() => message?,
        };
        let Some(message) = message else {
            return Ok(None);
        };

        session.receive(&message).await?;
    }
}

fn too_slow() -> Exception {
    Exception::new("A browser did not read the messages of its channels in time.")
        .code("E_CHANNEL_SLOW")
        .help("The connection was closed, and the browser connects again.")
}

struct Session {
    ctx: Context,
    connection: Arc<Connection>,
    cluster: Option<Arc<Cluster>>,
    /// The channels that it is in, by the name that the browser knows.
    joined: HashMap<String, Joined>,
    max_channels: usize,
    rate: Rate,
}

struct Joined {
    channel: Arc<Channel>,
    place: Arc<Place>,
}

impl Session {
    async fn send(&self, message: Message) -> Result<()> {
        Ok(self.connection.sender.give(message).await?)
    }

    /// Give an error to the handler of errors, and keep the connection.
    async fn fail(&self, error: Exception) {
        upgrade::report(&self.ctx, error).await;
    }

    async fn receive(&mut self, message: &Message) -> Result<()> {
        match self.rate.count() {
            Counted::Allowed => {}
            // Once in each second, so the log and the browser do not receive all of them.
            Counted::FirstOver => {
                self.fail(too_many()).await;

                return self.send(protocol::too_many(self.rate.limit)).await;
            }
            Counted::Over => return Ok(()),
        }

        let incoming: Incoming = message.json()?;

        match incoming.event.as_str() {
            "pusher:ping" => {
                self.send(protocol::event("pusher:pong", None, &Value::default()))
                    .await
            }
            "pusher:subscribe" => self.enter(read(incoming.data)?).await,
            "pusher:unsubscribe" => {
                let subscription: Subscription = read(incoming.data)?;

                self.leave(&subscription.channel);
                Ok(())
            }
            event => match event.strip_prefix(CLIENT) {
                Some(event) => self.hear(event, &incoming).await,
                // As the events of newer versions of the protocol.
                None => {
                    let error = format!("The browser sent the unknown event `{event}`.");

                    self.fail(BadRequestException::new(error).code("E_CHANNEL_EVENT"))
                        .await;
                    Ok(())
                }
            },
        }
    }

    async fn enter(&mut self, subscription: Subscription) -> Result<()> {
        let (channel, place, owner) = match self.check(&subscription) {
            Ok(checked) => checked,
            Err(error) => {
                let answer = protocol::refused(&subscription.channel, &upgrade::shown(&error));

                self.fail(error).await;

                return self.send(answer).await;
            }
        };
        let is_presence = channel.kind == Kind::Presence;

        if !owner::add(&self.connection, &owner) {
            self.connection.end(End::Disconnected);

            return Ok(());
        }

        match (&self.cluster, &place.member) {
            (Some(cluster), Some(member)) if is_presence => {
                // The same connection may enter again, as someone else.
                self.leave_as_member(&subscription.channel);
                hub::reserve(&subscription.channel, &self.connection, member);

                let state = cluster
                    .enter(&subscription.channel, &self.connection.id, member)
                    .await;

                hub::confirm(&subscription.channel, &self.connection, state);
            }
            _ => hub::join(
                &subscription.channel,
                &self.connection,
                place.member.clone(),
                is_presence,
            ),
        }

        self.joined
            .insert(subscription.channel, Joined { channel, place });
        Ok(())
    }

    /// Find the channel and check that this connection may enter it.
    fn check(&self, subscription: &Subscription) -> Result<(Arc<Channel>, Arc<Place>, Owner)> {
        let wire = &subscription.channel;
        let (kind, name) = split(wire);
        let (channel, params) = registry::find(name)
            .filter(|(channel, _)| channel.kind == kind)
            .ok_or_else(|| {
                ForbiddenException::new(format!("No channel has the name {wire:?}."))
                    .code("E_CHANNEL_NOT_FOUND")
            })?;

        if !self.joined.contains_key(wire) && self.joined.len() >= self.max_channels {
            return Err(ForbiddenException::new(format!(
                "A connection may be in {} channels.",
                self.max_channels
            ))
            .code("E_CHANNEL_TOO_MANY"));
        }

        let data = &subscription.channel_data;
        let mut member = None;
        let mut owner = Owner::default();

        if kind != Kind::Public {
            owner = grant::check(&subscription.auth, &self.connection.id, wire, data)?;
            member = serde_json::from_str(data)
                .ok()
                .and_then(|data| Member::from_json(&data));
        }

        let place = Place {
            name: name.to_string(),
            params,
            member,
            socket_id: Arc::clone(&self.connection.id),
        };

        Ok((channel, Arc::new(place), owner))
    }

    fn leave(&mut self, wire: &str) {
        if let Some(joined) = self.joined.remove(wire) {
            match joined.channel.kind {
                Kind::Presence => self.leave_as_member(wire),
                _ => drop(hub::take(wire, &self.connection.id)),
            }
        }
    }

    /// Leave a presence channel, and tell who stays.
    fn leave_as_member(&self, wire: &str) {
        let Some(member) = hub::take(wire, &self.connection.id) else {
            return;
        };

        match &self.cluster {
            Some(cluster) => cluster.leave(wire, &self.connection.id, &member),
            None => hub::left_alone(wire, member.id()),
        }
    }

    /// Give a message to its method, or to the other browsers, and answer it.
    async fn hear(&self, event: &str, incoming: &Incoming) -> Result<()> {
        let result = upgrade::caught(self.handle(event, incoming)).await;
        let answer = match result {
            Ok(_) if incoming.id.is_null() => return Ok(()),
            Ok(data) => Ok(data),
            Err(error) => {
                let shown = upgrade::shown(&error);

                self.fail(error).await;
                Err(shown)
            }
        };

        self.send(protocol::reply(&incoming.channel, &incoming.id, answer))
            .await
    }

    async fn handle(&self, event: &str, incoming: &Incoming) -> Result<Value> {
        let wire = &incoming.channel;
        let joined = self.joined.get(wire).ok_or_else(|| {
            ForbiddenException::new("Enter the channel before you send a message in it.")
                .code("E_CHANNEL_NOT_JOINED")
        })?;

        if let Some(handler) = joined.channel.handler(event) {
            let ctx = ChannelContext::new(Arc::clone(&joined.place), incoming.data.clone());

            return handler(ctx).await;
        }

        if !joined.channel.whispers() {
            return Err(ForbiddenException::new(format!(
                "The channel does not receive the event {event:?}."
            ))
            .code("E_CHANNEL_EVENT")
            .help("Receive it with `.on()`, or let the browsers talk with `.whispers()`."));
        }

        let message = protocol::event(&incoming.event, Some(wire), &incoming.data);

        hub::publish(wire, &message, Some(&self.connection.id));

        if let Some(cluster) = &self.cluster {
            cluster.whisper(wire, &message, Some(&self.connection.id));
        }

        Ok(Value::Null)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let wires: Vec<String> = self.joined.keys().cloned().collect();

        for wire in wires {
            self.leave(&wire);
        }

        owner::remove(&self.connection);
        self.connection.close();
    }
}

/// The kind and the name of what the browser knows as `private-orders.7`.
fn split(wire: &str) -> (Kind, &str) {
    for kind in [Kind::Private, Kind::Presence] {
        if let Some(name) = wire.strip_prefix(kind.prefix()) {
            return (kind, name);
        }
    }

    (Kind::Public, wire)
}

/// The data of an event of the protocol, which may come as a text with JSON.
fn read<T: DeserializeOwned>(data: Value) -> Result<T> {
    let read = match data {
        Value::String(text) => serde_json::from_str(&text),
        data => serde_json::from_value(data),
    };

    read.map_err(|_| {
        BadRequestException::new("The browser sent an event of the protocol without its data.")
            .code("E_CHANNEL_MESSAGE")
    })
}

fn too_many() -> Exception {
    Exception::new("A browser sent more messages than `websocket.max_messages_per_second`.")
        .status(429)
        .code("E_CHANNEL_RATE")
}

/// The messages of a connection in this second.
struct Rate {
    limit: usize,
    count: usize,
    since: Instant,
}

enum Counted {
    Allowed,
    FirstOver,
    Over,
}

impl Rate {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            count: 0,
            since: Instant::now(),
        }
    }

    fn count(&mut self) -> Counted {
        if self.since.elapsed() >= Duration::from_secs(1) {
            self.count = 0;
            self.since = Instant::now();
        }

        self.count += 1;

        if self.count <= self.limit {
            Counted::Allowed
        } else if self.count == self.limit + 1 {
            Counted::FirstOver
        } else {
            Counted::Over
        }
    }
}
