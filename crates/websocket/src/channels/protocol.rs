//! The messages of the protocol of Pusher, version 7.

use athenna_common::{Exception, Value, json};
use serde::Deserialize;

use super::member::Member;
use crate::Message;

/// The answer to a message with an `id`, which Pusher does not have.
const REPLY: &str = "athenna:reply";

/// How long a browser waits in silence before it asks if the server is there, in seconds.
const ACTIVITY_TIMEOUT: u32 = 60;

/// The code of Pusher for too many messages.
const TOO_MANY: u16 = 4301;

/// The start of the events that the browser sends.
pub(crate) const CLIENT: &str = "client-";

/// A message of the browser.
#[derive(Debug, Deserialize)]
pub(crate) struct Incoming {
    pub(crate) event: String,
    #[serde(default)]
    pub(crate) channel: String,
    #[serde(default)]
    pub(crate) data: Value,
    /// The number of a message that waits for an answer.
    #[serde(default)]
    pub(crate) id: Value,
}

/// What the browser sends to enter or to leave a channel.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Subscription {
    #[serde(default)]
    pub(crate) channel: String,
    #[serde(default)]
    pub(crate) auth: String,
    #[serde(default)]
    pub(crate) channel_data: String,
}

/// A message to the browser. The data is a text with JSON, as Pusher writes it.
pub(crate) fn event(name: &str, channel: Option<&str>, data: &Value) -> Message {
    let mut message = json!({ "event": name, "data": data.to_string() });

    if let Some(channel) = channel {
        message["channel"] = channel.into();
    }

    message.into()
}

pub(crate) fn established(socket_id: &str) -> Message {
    let data = json!({ "socket_id": socket_id, "activity_timeout": ACTIVITY_TIMEOUT });

    event("pusher:connection_established", None, &data)
}

pub(crate) fn succeeded(channel: &str, data: &Value) -> Message {
    event(
        "pusher_internal:subscription_succeeded",
        Some(channel),
        data,
    )
}

pub(crate) fn member_added(channel: &str, member: &Member) -> Message {
    event(
        "pusher_internal:member_added",
        Some(channel),
        &member.to_json(),
    )
}

pub(crate) fn member_removed(channel: &str, user: &str) -> Message {
    event(
        "pusher_internal:member_removed",
        Some(channel),
        &json!({ "user_id": user }),
    )
}

pub(crate) fn refused(channel: &str, error: &Value) -> Message {
    let data = json!({
        "type": "AuthError",
        "error": error["message"],
        "status": error["status"],
    });

    event("pusher:subscription_error", Some(channel), &data)
}

pub(crate) fn too_many(limit: usize) -> Message {
    let message = format!("Only {limit} messages may be sent in a second.");

    event(
        "pusher:error",
        None,
        &json!({ "code": TOO_MANY, "message": message }),
    )
}

/// What a method returned, or the error that the browser may see.
pub(crate) fn reply(channel: &str, id: &Value, result: Result<Value, Value>) -> Message {
    let data = match result {
        Ok(data) => json!({ "id": id, "data": data }),
        Err(error) => json!({ "id": id, "error": error }),
    };

    event(REPLY, Some(channel), &data)
}

/// The error of an event whose name is of the protocol.
pub(crate) fn reserved(name: &str) -> Option<Exception> {
    let is_reserved = ["pusher:", "pusher_internal:", "athenna:", CLIENT]
        .iter()
        .any(|prefix| name.starts_with(prefix));

    is_reserved.then(|| {
        Exception::new(format!(
            "The event `{name}` has a name of the protocol of the channels."
        ))
        .code("E_CHANNEL_EVENT")
        .help("Give it a name that does not start with `pusher:`, `athenna:` or `client-`.")
    })
}
