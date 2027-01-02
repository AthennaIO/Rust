//! The channels of this server and the connections in each one.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, RwLock};

use athenna_common::{Value, json};

use super::connection::{Connection, End};
use super::member::Member;
use super::protocol;
use crate::Message;

/// How many messages may wait while Redis says who is in the channel.
const HELD: usize = 256;

/// The channels with someone inside, by the name that the browser knows.
static ROOMS: LazyLock<RwLock<HashMap<String, Arc<Room>>>> = LazyLock::new(Default::default);

#[derive(Default)]
struct Room(Mutex<Seats>);

type Seats = HashMap<Arc<str>, Seat>;

struct Seat {
    connection: Arc<Connection>,
    member: Option<Member>,
    /// The place, in the messages of every server, of the list of people that the browser has.
    /// With one server it is 0.
    version: u64,
    /// It saw a change of the people that the other servers did not.
    is_alone: bool,
    /// What came before the list, which goes first.
    held: Option<Vec<(u64, Message)>>,
}

/// Who is in a presence channel, of every server.
pub(crate) struct State {
    pub(crate) version: u64,
    pub(crate) members: Vec<Member>,
}

impl Room {
    fn seats(&self) -> MutexGuard<'_, Seats> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Seat {
    /// Send a message. A change of the people has a version, and an old one is already in the
    /// list of the browser.
    fn give(&mut self, message: &Message, version: u64) {
        if version > 0 && version <= self.version {
            return;
        }

        match &mut self.held {
            Some(held) if held.len() < HELD => held.push((version, message.clone())),
            Some(_) => self.connection.end(End::Slow),
            None => self.connection.push(message.clone()),
        }
    }
}

/// The seats of a channel, which exists from now on.
fn sit<T>(channel: &str, change: impl FnOnce(&mut Seats) -> T) -> T {
    // Kept until the seats are, so the room is not taken away meanwhile.
    let mut rooms = ROOMS.write().unwrap_or_else(PoisonError::into_inner);
    let room = Arc::clone(rooms.entry(channel.to_string()).or_default());
    let mut seats = room.seats();

    drop(rooms);
    change(&mut seats)
}

/// Put a connection in a channel and tell it. In a presence channel, `shown` is true, and
/// the others know who came, unless another tab of the same person is already there.
pub(crate) fn join(
    channel: &str,
    connection: &Arc<Connection>,
    member: Option<Member>,
    shown: bool,
) {
    sit(channel, |seats| {
        let seat = Seat {
            connection: Arc::clone(connection),
            member,
            version: 0,
            is_alone: false,
            held: None,
        };

        seats.insert(Arc::clone(&connection.id), seat);
        welcome(seats, channel, connection, shown);
    });
}

/// Keep the place of a connection until [`confirm()`], so it misses nothing while Redis says
/// who is in the channel.
pub(crate) fn reserve(channel: &str, connection: &Arc<Connection>, member: &Member) {
    sit(channel, |seats| {
        let seat = Seat {
            connection: Arc::clone(connection),
            member: Some(member.clone()),
            version: 0,
            is_alone: false,
            held: Some(Vec::new()),
        };

        seats.insert(Arc::clone(&connection.id), seat);
    });
}

/// Tell a connection who is in the channel. Without the state, as with Redis down, it sees
/// the people of this server.
pub(crate) fn confirm(channel: &str, connection: &Arc<Connection>, state: Option<State>) {
    sit(channel, |seats| {
        let held = seats
            .get_mut(&connection.id)
            .and_then(|seat| seat.held.take())
            .unwrap_or_default();

        match state {
            Some(state) => {
                let people = presence(&by_id(&state.members));

                connection.push(protocol::succeeded(channel, &people));

                if let Some(seat) = seats.get_mut(&connection.id) {
                    seat.version = state.version;
                }
            }
            None => {
                welcome(seats, channel, connection, true);
                mark_alone(seats);
            }
        }

        if let Some(seat) = seats.get_mut(&connection.id) {
            for (version, message) in held {
                seat.give(&message, version);
            }
        }
    });
}

/// Tell a connection that it is in the channel, and the others of this server who came.
fn welcome(seats: &mut Seats, channel: &str, connection: &Arc<Connection>, shown: bool) {
    let state = match shown {
        true => presence(&people(seats)),
        false => json!({}),
    };

    connection.push(protocol::succeeded(channel, &state));

    let member = seats
        .get(&connection.id)
        .and_then(|seat| seat.member.clone())
        .filter(|member| shown && !has(seats, member.id(), Some(&connection.id)));

    if let Some(member) = member {
        let message = protocol::member_added(channel, &member);

        tell(seats, &message, Some(&connection.id), 0);
    }
}

fn mark_alone(seats: &mut Seats) {
    for seat in seats.values_mut() {
        seat.is_alone = true;
    }
}

/// Take a connection out of a channel, and give who it was.
pub(crate) fn take(channel: &str, socket_id: &str) -> Option<Member> {
    let mut rooms = ROOMS.write().unwrap_or_else(PoisonError::into_inner);
    let room = rooms.get(channel).cloned()?;
    let mut seats = room.seats();
    let left = seats.remove(socket_id);

    if seats.is_empty() {
        rooms.remove(channel);
    }

    left?.member
}

/// Tell this server that someone left, when the person has no other tab in it.
pub(crate) fn left_alone(channel: &str, user: &str) {
    if let Some(room) = room(channel) {
        let mut seats = room.seats();

        if !has(&seats, user, None) {
            tell(
                &mut seats,
                &protocol::member_removed(channel, user),
                None,
                0,
            );
            mark_alone(&mut seats);
        }
    }
}

/// Send a message to who is in a channel, but one connection.
pub(crate) fn publish(channel: &str, message: &Message, except: Option<&str>) {
    change(channel, message, except, 0);
}

fn change(channel: &str, message: &Message, except: Option<&str>, version: u64) {
    if let Some(room) = room(channel) {
        tell(&mut room.seats(), message, except, version);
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

fn tell(seats: &mut Seats, message: &Message, except: Option<&str>, version: u64) {
    for (id, seat) in seats {
        if except != Some(&**id) {
            seat.give(message, version);
        }
    }
}

/// Tell if a person is in the channel, in another connection than `except`.
fn has(seats: &Seats, user: &str, except: Option<&str>) -> bool {
    seats.iter().any(|(id, seat)| {
        except != Some(&**id) && seat.member.as_ref().is_some_and(|each| each.id() == user)
    })
}

fn people(seats: &Seats) -> BTreeMap<&str, &Member> {
    by_id(seats.values().filter_map(|seat| seat.member.as_ref()))
}

/// Each person once, by the order of the ids.
fn by_id<'a>(members: impl IntoIterator<Item = &'a Member>) -> BTreeMap<&'a str, &'a Member> {
    members
        .into_iter()
        .map(|member| (member.id(), member))
        .collect()
}

fn presence(people: &BTreeMap<&str, &Member>) -> Value {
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

/// What only the other servers ask for.
#[cfg(feature = "redis")]
mod remote {
    use super::{End, Member, PoisonError, ROOMS, Seats, by_id, change, protocol, room};
    use crate::channels::Kind;

    pub(crate) fn came(channel: &str, member: &Member, version: u64, socket_id: &str) {
        let message = protocol::member_added(channel, member);

        change(channel, &message, Some(socket_id), version);
    }

    pub(crate) fn left(channel: &str, user: &str, version: u64) {
        change(
            channel,
            &protocol::member_removed(channel, user),
            None,
            version,
        );
    }

    /// Tell if this server has someone in the channel.
    pub(crate) fn is_open(channel: &str) -> bool {
        room(channel).is_some()
    }

    pub(crate) fn once(members: &[Member]) -> Vec<Member> {
        by_id(members).into_values().cloned().collect()
    }

    fn each_presence(mut run: impl FnMut(&str, &mut Seats)) {
        let rooms = ROOMS.read().unwrap_or_else(PoisonError::into_inner);

        for (channel, room) in rooms.iter() {
            if channel.starts_with(Kind::Presence.prefix()) {
                run(channel, &mut room.seats());
            }
        }
    }

    /// Close who saw people come or leave while Redis was away.
    pub(crate) fn end_alone() {
        each_presence(|_, seats| {
            for seat in seats.values().filter(|seat| seat.is_alone) {
                seat.connection.end(End::Renewed);
            }
        });
    }

    /// The channel, the connection and the person of each place in the presence channels.
    pub(crate) fn present() -> Vec<(String, String, Member)> {
        let mut present = Vec::new();

        each_presence(|channel, seats| {
            for (id, seat) in seats.iter() {
                if let Some(member) = &seat.member
                    && !seat.connection.is_ended()
                {
                    present.push((channel.to_string(), id.to_string(), member.clone()));
                }
            }
        });
        present
    }
}

#[cfg(feature = "redis")]
pub(crate) use remote::{came, end_alone, is_open, left, once, present};
