//! Whose each connection is, to close the ones of a person or of a session.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use athenna_common::Result;
use athenna_crypt::framework;
use athenna_http::__private::upgrade::SessionChange;

use super::connection::{Connection, End};
use super::{cluster, grant};

const USER: &str = "athenna:websocket:v1:user";

const SESSION: &str = "athenna:websocket:v1:session";

static OWNERS: LazyLock<Mutex<Owners>> = LazyLock::new(Default::default);

/// Who asked to enter a channel. The browser carries it, so it has codes, and never the id
/// of the session, which a script of the page must not read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) user: String,
    pub(crate) session: String,
}

impl Owner {
    pub(crate) fn new(user: Option<&str>, session: Option<&str>) -> Result<Self> {
        let code = |info, id: Option<&str>| match id {
            Some(id) => framework::sign(info, id.as_bytes()),
            None => Ok(String::new()),
        };

        Ok(Self {
            user: code(USER, user)?,
            session: code(SESSION, session)?,
        })
    }
}

/// A change of whose the connections are, which the other servers have to know.
#[derive(Debug, Clone)]
pub(crate) enum OwnerChange {
    Ended(String),
    Moved { from: String, to: String },
}

#[derive(Default)]
struct Owners {
    /// The connections of each code, by their ids.
    connections: HashMap<String, HashMap<Arc<str>, Arc<Connection>>>,
    /// What happened to a code while a signature with it is still valid.
    past: HashMap<String, Past>,
}

struct Past {
    at: Instant,
    /// The new code of a session, or `None` when its connections were closed.
    moved_to: Option<String>,
}

impl Owners {
    fn remember(&mut self, code: &str, moved_to: Option<String>) {
        let at = Instant::now();

        self.past
            .retain(|_, past| past.at.elapsed() < grant::LASTS * 2);
        self.past.insert(code.to_string(), Past { at, moved_to });
    }

    /// The code that a signature means now, or `None` when its connections were closed after
    /// this one opened.
    fn current(&self, code: &str, opened: Instant) -> Option<String> {
        let mut code = code;

        while let Some(past) = self.past.get(code) {
            match &past.moved_to {
                Some(next) => code = next,
                None if past.at >= opened => return None,
                None => break,
            }
        }

        Some(code.to_string())
    }
}

fn owners() -> MutexGuard<'static, Owners> {
    OWNERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Say whose a connection is. It is `false` when the person was disconnected after the
/// connection opened, so an old signature opens nothing.
pub(crate) fn add(connection: &Arc<Connection>, owner: &Owner) -> bool {
    let mut owners = owners();

    for code in [&owner.user, &owner.session] {
        if code.is_empty() {
            continue;
        }

        let Some(code) = owners.current(code, connection.opened) else {
            return false;
        };

        owners
            .connections
            .entry(code.clone())
            .or_default()
            .insert(Arc::clone(&connection.id), Arc::clone(connection));
        connection.codes().insert(code);
    }

    true
}

/// Forget a connection that closed.
pub(crate) fn remove(connection: &Connection) {
    let mut owners = owners();

    for code in connection.codes().drain() {
        if let Some(connections) = owners.connections.get_mut(&code) {
            connections.remove(&connection.id);

            if connections.is_empty() {
                owners.connections.remove(&code);
            }
        }
    }
}

/// Close every connection of a person.
pub(crate) async fn disconnect(user: &str) -> Result<()> {
    let code = Owner::new(Some(user), None)?.user;

    close(&code);

    match cluster::current()? {
        Some(cluster) => cluster.disconnect(code).await,
        None => Ok(()),
    }
}

/// Close the connections of a session that ended, and follow the ones whose id changed.
pub(crate) fn session_changed(change: SessionChange<'_>) -> Result<()> {
    let code = |id| Owner::new(None, Some(id)).map(|owner| owner.session);

    let change = match change {
        SessionChange::Ended(id) => OwnerChange::Ended(code(id)?),
        SessionChange::Moved { from, to } => OwnerChange::Moved {
            from: code(from)?,
            to: code(to)?,
        },
    };

    match &change {
        OwnerChange::Ended(code) => close(code),
        OwnerChange::Moved { from, to } => rename(from, to),
    }

    if let Some(cluster) = cluster::current()? {
        cluster.owner(change);
    }

    Ok(())
}

pub(crate) fn close(code: &str) {
    let mut owners = owners();

    owners.remember(code, None);

    for connection in owners.connections.remove(code).unwrap_or_default().values() {
        connection.end(End::Disconnected);
    }
}

pub(crate) fn rename(from: &str, to: &str) {
    let mut owners = owners();

    owners.remember(from, Some(to.to_string()));

    let Some(moved) = owners.connections.remove(from) else {
        return;
    };

    for connection in moved.values() {
        let mut codes = connection.codes();

        codes.remove(from);
        codes.insert(to.to_string());
    }

    owners
        .connections
        .entry(to.to_string())
        .or_default()
        .extend(moved);
}
