//! The connections of the browsers with this server.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use athenna_common::Result;
use tokio::sync::Notify;

use crate::{Message, SocketSender};

static ALL: LazyLock<Mutex<HashMap<Arc<str>, Arc<Connection>>>> = LazyLock::new(Default::default);

fn all() -> MutexGuard<'static, HashMap<Arc<str>, Arc<Connection>>> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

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
    /// Something of another server was lost, so the page has to read its data again.
    #[cfg(feature = "redis")]
    Renewed,
}

impl Connection {
    pub(crate) fn open(sender: SocketSender) -> Result<Arc<Self>> {
        let connection = Arc::new(Self {
            id: new_id()?.into(),
            sender,
            opened: Instant::now(),
            codes: Mutex::default(),
            end: OnceLock::new(),
            ended: Notify::new(),
        });

        all().insert(Arc::clone(&connection.id), Arc::clone(&connection));
        Ok(connection)
    }

    /// Forget a connection that closed.
    pub(crate) fn close(&self) {
        all().remove(&self.id);
    }

    /// Send without waiting. A connection that does not keep up is told to end, so it never
    /// holds who sends nor the others.
    pub(super) fn push(&self, message: Message) {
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

    #[cfg(feature = "redis")]
    pub(crate) fn is_ended(&self) -> bool {
        self.end.get().is_some()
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

/// How long it takes to close every connection, so the browsers do not come back at once.
#[cfg(feature = "redis")]
const RENEWED_IN: std::time::Duration = std::time::Duration::from_secs(5);

/// Close every connection, a few at a time, after this server lost something of the others. The
/// browsers come back, ask again to enter, and read their data again.
#[cfg(feature = "redis")]
pub(crate) fn renew() {
    let connections: Vec<Arc<Connection>> = all().values().cloned().collect();
    let Ok(count) = u32::try_from(connections.len().max(1)) else {
        return;
    };

    tokio::spawn(async move {
        let start = tokio::time::Instant::now();

        for (place, connection) in (1..).zip(connections) {
            connection.end(End::Renewed);
            tokio::time::sleep_until(start + RENEWED_IN * place / count).await;
        }
    });
}
