//! What a server tells the others, signed, so writing in Redis is not enough to talk to the
//! browsers.

use athenna_common::Result;
use athenna_crypt::framework;
use serde::{Deserialize, Serialize};

const INFO: &str = "athenna:websocket:v1:cluster";

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Envelope {
    /// The server that sent it.
    pub(super) from: String,
    /// The number that its server gave, so a message that was sent again is dropped. It is 0 for
    /// what is never sent again.
    #[serde(default)]
    pub(super) number: u64,
    pub(super) what: What,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum What {
    Event {
        channel: String,
        text: String,
        except: Option<String>,
    },
    Ended {
        code: String,
    },
    Moved {
        from: String,
        to: String,
    },
    /// Someone came to a presence channel.
    Came {
        channel: String,
        member: String,
        socket_id: String,
    },
    Left {
        channel: String,
        user: String,
    },
    /// The server is up.
    Beat,
}

impl Envelope {
    pub(super) fn seal(&self) -> Result<String> {
        let text = serde_json::to_string(self)?;

        Ok(format!("{}{text}", framework::sign(INFO, text.as_bytes())?))
    }

    /// Read a message and its place, the number that Redis put after it in a line of its own.
    /// A whisper has none.
    pub(super) fn open(payload: &str) -> Option<(Self, Option<u64>)> {
        let (sealed, place) = match payload.split_once('\n') {
            Some((sealed, place)) => (sealed, Some(place.parse().ok()?)),
            None => (payload, None),
        };
        let (signature, text) = sealed.split_at_checked(sealed.find('{')?)?;

        if !framework::verify(INFO, text.as_bytes(), signature).ok()? {
            return None;
        }

        Some((serde_json::from_str(text).ok()?, place))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use athenna_config::prelude::*;

    use super::*;

    #[test]
    fn only_a_signed_message_opens() {
        Env::set(
            "APP_KEY",
            "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=",
        );

        let sealed = Envelope {
            from: "a".into(),
            number: 7,
            what: What::Ended { code: "x".into() },
        }
        .seal()
        .unwrap();
        let (opened, place) = Envelope::open(&format!("{sealed}\n42")).unwrap();

        assert_eq!((opened.number, place), (7, Some(42)));
        assert!(Envelope::open(&sealed.replace(":7", ":8")).is_none());
        assert!(Envelope::open("{}").is_none());
        assert!(Envelope::open("").is_none());
    }
}
