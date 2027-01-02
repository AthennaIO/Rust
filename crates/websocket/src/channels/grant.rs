//! The signature that lets a connection enter a channel. The route of the channel gives it
//! after the middlewares and the `join`, and the socket brings it back.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use athenna_common::Result;
use athenna_crypt::framework;
use athenna_http::ForbiddenException;

use super::owner::Owner;

const INFO: &str = "athenna:websocket:v1:channel";

/// How long the browser has to use it, so who lost the access does not come back with an old
/// one in the same connection.
pub(crate) const LASTS: Duration = Duration::from_secs(60);

/// Sign the entry of a connection in a channel, as
/// `<expires>:<user>:<session>:<signature>`. No part before the data may have a `:`, so two
/// entries never give the same text.
pub(crate) fn sign(socket_id: &str, channel: &str, data: &str, owner: &Owner) -> Result<String> {
    let expires = now() + LASTS.as_secs();
    let head = format!("{expires}:{}:{}", owner.user, owner.session);
    let signature = framework::sign(
        INFO,
        format!("{head}:{socket_id}:{channel}:{data}").as_bytes(),
    )?;

    Ok(format!("{head}:{signature}"))
}

/// Refuse a signature that is not of this connection, of this channel and of this data.
pub(crate) fn check(auth: &str, socket_id: &str, channel: &str, data: &str) -> Result<Owner> {
    let refused = || {
        ForbiddenException::new("The signature of the channel is not valid.")
            .code("E_CHANNEL_SIGNATURE")
    };
    let (head, signature) = auth.rsplit_once(':').ok_or_else(refused)?;
    let parts: Vec<&str> = head.split(':').collect();
    let [expires, user, session] = parts[..] else {
        return Err(refused());
    };
    let expires: u64 = expires.parse().map_err(|_| refused())?;
    let text = format!("{head}:{socket_id}:{channel}:{data}");

    if framework::verify(INFO, text.as_bytes(), signature)? && now() <= expires {
        return Ok(Owner {
            user: user.to_string(),
            session: session.to_string(),
        });
    }

    Err(refused())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
