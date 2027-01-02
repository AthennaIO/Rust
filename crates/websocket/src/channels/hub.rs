//! The connections of this server and the channels that they are in.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::Instant;

use athenna_common::{Result, Value, json};
use tokio::sync::Notify;

use super::member::Member;
use super::protocol;
use crate::{Message, SocketSender};

/// The channels with someone inside, by the name that the browser knows.
static ROOMS: LazyLock<RwLock<HashMap<String, Arc<Room>>>> = LazyLock::new(Default::default);

/// A connection of a browser, which may be in many channels.
pub(crate) struct Connection {
    pub(crate) id: Arc<str>,
    pub(crate) sender: SocketSender,
    pub(crate) opened: Instant,
    /// Whose it is, which only `owner` changes.
    codes: Mutex<HashSet<String>>,
    end: OnceLock<End>,
    ended: Notify,
}

/// Why the server closes a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// Too many messages wait for the browser.
    Slow,
    /// The person was disconnected, or logged out.
    Disconnected,
}

impl Connection {
    pub(crate) fn new(sender: SocketSender) -> Result<Self> {
        Ok(Self {
            id: new_id()?.into(),
            sender,
            opened: Instant::now(),
            codes: Mutex::default(),
            end: OnceLock::new(),
            ended: Notify::new(),
        })
    }

    /// Send without waiting. A connection that does not keep up is told to end, so it never
    /// holds who sends nor the others.
    fn push(&self, message: Message) {
        if self.end.get().is_none() && !self.sender.try_give(message) {
            self.end(End::Slow);
        }
    }

    /// Close it. From now on it receives nothing, even while a method of it still runs.
    pub(crate) fn end(&self, end: End) {
        // The first reason stays.
        let _ = self.end.set(end);

        self.ended.notify_one();
    }

    /// Wait until the connection has to close.
    pub(crate) async fn ended(&self) -> End {
        loop {
            if let Some(end) = self.end.get() {
                return *end;
            }

            self.ended.notified().await;
        }
    }

    pub(crate) fn codes(&self) -> MutexGuard<'_, HashSet<String>> {
        self.codes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Two numbers with a dot, as in Pusher, that nobody guesses.
fn new_id() -> Result<String> {
    let mut bytes = [0; 16];

    athenna_crypt::framework::random(&mut bytes)?;

    let number = u128::from_le_bytes(bytes);

    Ok(format!(
        "{}.{}",
        number >> 64,
        number & u128::from(u64::MAX)
    ))
}

#[derive(Default)]
struct Room(Mutex<HashMap<Arc<str>, Seat>>);

struct Seat {
    connection: Arc<Connection>,
    member: Option<Member>,
}

impl Room {
    fn seats(&self) -> MutexGuard<'_, HashMap<Arc<str>, Seat>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Put a connection in a channel and tell it. In a presence channel, `shown` is true, and
/// the others know who came, unless another tab of the same person is already there.
pub(crate) fn join(
    channel: &str,
    connection: &Arc<Connection>,
    member: Option<Member>,
    shown: bool,
) {
    // Kept until the end, so the room is not taken away meanwhile.
    let mut rooms = ROOMS.write().unwrap_or_else(PoisonError::into_inner);
    let room = Arc::clone(rooms.entry(channel.to_string()).or_default());
    let mut seats = room.seats();

    drop(rooms);

    let is_new = member
        .as_ref()
        .filter(|_| shown)
        .filter(|member| !has(&seats, member.id()))
        .cloned();
    let seat = Seat {
        connection: Arc::clone(connection),
        member,
    };

    seats.insert(Arc::clone(&connection.id), seat);

    let state = if shown { presence(&seats) } else { json!({}) };

    connection.push(protocol::succeeded(channel, &state));

    if let Some(member) = is_new {
        let message = protocol::event(
            "pusher_internal:member_added",
            Some(channel),
            &member.to_json(),
        );

        tell(&seats, &message, Some(&connection.id));
    }
}

/// Take a connection out of a channel, and tell the others when the person has no other tab.
pub(crate) fn leave(channel: &str, socket_id: &str, shown: bool) {
    let mut rooms = ROOMS.write().unwrap_or_else(PoisonError::into_inner);
    let Some(room) = rooms.get(channel).cloned() else {
        return;
    };
    let mut seats = room.seats();
    let left = seats.remove(socket_id);

    if seats.is_empty() {
        rooms.remove(channel);
    }

    drop(rooms);

    let gone = left
        .and_then(|seat| seat.member)
        .filter(|member| shown && !has(&seats, member.id()));

    if let Some(member) = gone {
        let message = protocol::event(
            "pusher_internal:member_removed",
            Some(channel),
            &json!({ "user_id": member.id() }),
        );

        tell(&seats, &message, None);
    }
}

/// Send a message to who is in a channel, but one connection.
pub(crate) fn publish(channel: &str, message: &Message, except: Option<&str>) {
    if let Some(room) = room(channel) {
        tell(&room.seats(), message, except);
    }
}

/// The people in a channel, each one once.
pub(crate) fn members(channel: &str) -> Vec<Member> {
    room(channel)
        .map(|room| people(&room.seats()).into_values().cloned().collect())
        .unwrap_or_default()
}

fn room(channel: &str) -> Option<Arc<Room>> {
    ROOMS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(channel)
        .cloned()
}

fn tell(seats: &HashMap<Arc<str>, Seat>, message: &Message, except: Option<&str>) {
    for (id, seat) in seats {
        if except != Some(&**id) {
            seat.connection.push(message.clone());
        }
    }
}

fn has(seats: &HashMap<Arc<str>, Seat>, member: &str) -> bool {
    seats
        .values()
        .any(|seat| seat.member.as_ref().is_some_and(|each| each.id() == member))
}

fn people(seats: &HashMap<Arc<str>, Seat>) -> BTreeMap<&str, &Member> {
    seats
        .values()
        .filter_map(|seat| seat.member.as_ref())
        .map(|member| (member.id(), member))
        .collect()
}

fn presence(seats: &HashMap<Arc<str>, Seat>) -> Value {
    let people = people(seats);
    let hash: HashMap<&str, &Value> = people
        .iter()
        .map(|(id, member)| (*id, member.info()))
        .collect();

    json!({
        "presence": {
            "count": people.len(),
            "ids": people.keys().collect::<Vec<_>>(),
            "hash": hash,
        }
    })
}
