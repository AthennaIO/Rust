//! What stands for the other servers without the feature `redis`: nothing.

use std::sync::Arc;

use athenna_common::{Exception, Result};
use athenna_config::Config;

use super::hub::State;
use super::member::Member;
use super::owner::OwnerChange;
use crate::{Message, WebSocketConfig};

/// It has no value, so none of its methods ever runs.
pub(crate) enum Cluster {}

pub(crate) fn current() -> Result<Option<Arc<Cluster>>> {
    match Config::get::<WebSocketConfig>().store.as_deref() {
        None | Some("") => Ok(None),
        Some(store) => Err(Exception::new(format!(
            "`websocket.store` is `{store}`, and the channels cannot use it."
        ))
        .code("E_CHANNEL_STORE")
        .help("Turn on the feature `redis` of `athenna-framework`.")),
    }
}

#[allow(clippy::unused_async, reason = "the same functions as with Redis")]
impl Cluster {
    pub(crate) async fn listen(self: &Arc<Self>) {
        match **self {}
    }

    pub(crate) async fn publish(&self, _: &str, _: &Message, _: Option<&str>) {
        match *self {}
    }

    pub(crate) fn whisper(&self, _: &str, _: &Message, _: Option<&str>) {
        match *self {}
    }

    pub(crate) fn owner(&self, _: OwnerChange) {
        match *self {}
    }

    pub(crate) async fn disconnect(&self, _: String) -> Result<()> {
        match *self {}
    }

    pub(crate) async fn enter(&self, _: &str, _: &str, _: &Member) -> Option<State> {
        match *self {}
    }

    pub(crate) fn leave(&self, _: &str, _: &str, _: &Member) {
        match *self {}
    }

    pub(crate) async fn flush(&self) {
        match *self {}
    }

    pub(crate) async fn members(&self, _: &str) -> Result<Vec<Member>> {
        match *self {}
    }
}
