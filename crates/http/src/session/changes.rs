//! Tells another package, as `athenna-websocket`, that a session ended or has a new id.

use std::sync::OnceLock;

use athenna_common::Result;

/// What happened to a session, after it was saved.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionChange<'a> {
    /// `flush()` or `invalidate()`: nobody is logged in with this id.
    Ended(&'a str),
    /// `regenerate()`: the same person has another id.
    Moved { from: &'a str, to: &'a str },
}

type Listener = fn(SessionChange<'_>) -> Result<()>;

static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Listen to the sessions. Only the first listener stays.
#[doc(hidden)]
pub fn on_session_change(listener: Listener) {
    // A second call has the same function, as only the channels listen.
    let _ = LISTENER.set(listener);
}

/// Tell what happened to the session `id`, which left the ids `left` in this request.
pub(super) fn tell(id: &str, left: &[String], ended: bool) -> Result<()> {
    let Some(listener) = LISTENER.get() else {
        return Ok(());
    };

    for from in left {
        listener(match ended {
            true => SessionChange::Ended(from),
            false => SessionChange::Moved { from, to: id },
        })?;
    }

    if ended {
        listener(SessionChange::Ended(id))?;
    }

    Ok(())
}
