use std::fmt::Display;

use athenna_common::{Exception, Result, Value, json};
use serde::Serialize;

/// Who is in a channel: an id, and what the others see of the person.
///
/// The `join` of a presence channel returns one. The one of a private channel may return
/// one too, so [`ChannelContext::member()`](crate::ChannelContext::member) tells who sent a
/// message, and then the others do not see it. In both, the browser of the person receives
/// it, so it has nothing secret.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_websocket::prelude::*;
///
/// let member = Member::new(7, json!({ "name": "Ana" }));
///
/// assert_eq!(member.id(), "7");
/// assert_eq!(member.info()["name"], "Ana");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    id: String,
    info: Value,
    /// Why the information could not be written as JSON, told when the person enters.
    problem: Option<String>,
}

impl Member {
    /// A person with an id, as the one of the database, and what the others see.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// assert_eq!(Member::new("ana", ()).id(), "ana");
    /// ```
    pub fn new(id: impl Display, info: impl Serialize) -> Self {
        let (info, problem) = match serde_json::to_value(info) {
            Ok(info) => (info, None),
            Err(error) => (Value::Null, Some(error.to_string())),
        };

        Self {
            id: id.to_string(),
            info,
            problem,
        }
    }

    /// The id of the person. Two tabs of the same person have the same one.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::prelude::*;
    ///
    /// assert_eq!(Member::new(7, ()).id(), "7");
    /// ```
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What the others see of the person.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_websocket::prelude::*;
    ///
    /// assert_eq!(Member::new(7, json!({ "name": "Ana" })).info()["name"], "Ana");
    /// ```
    pub fn info(&self) -> &Value {
        &self.info
    }

    /// The member as Pusher writes it.
    pub(crate) fn to_json(&self) -> Value {
        json!({ "user_id": self.id, "user_info": self.info })
    }

    pub(crate) fn from_json(json: &Value) -> Option<Self> {
        Some(Self {
            id: json.get("user_id")?.as_str()?.to_string(),
            info: json.get("user_info").cloned().unwrap_or_default(),
            problem: None,
        })
    }

    /// Read what another server wrote.
    #[cfg(feature = "redis")]
    pub(crate) fn from_text(text: &str) -> Option<Self> {
        Self::from_json(&serde_json::from_str(text).ok()?)
    }

    pub(crate) fn checked(self) -> Result<Self> {
        match self.problem {
            Some(problem) => Err(Exception::new(format!(
                "The information of the member cannot be written as JSON: {problem}."
            ))
            .code("E_CHANNEL_MEMBER")),
            None => Ok(self),
        }
    }
}
