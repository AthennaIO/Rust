//! The channels that the routes declare.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use super::Kind;
use super::on::Erased;
use super::pattern::{Params, Pattern, is_name};

static CHANNELS: RwLock<Vec<Arc<Channel>>> = RwLock::new(Vec::new());

pub(crate) struct Channel {
    pub(crate) pattern: Pattern,
    pub(crate) kind: Kind,
    settings: RwLock<Settings>,
}

/// What the functions after `channel()` still change.
#[derive(Default)]
struct Settings {
    whispers: bool,
    handlers: HashMap<String, Erased>,
}

impl Channel {
    pub(crate) fn whispers(&self) -> bool {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .whispers
    }

    pub(crate) fn handler(&self, event: &str) -> Option<Erased> {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .handlers
            .get(event)
            .cloned()
    }

    pub(crate) fn allow_whispers(&self) {
        self.settings
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .whispers = true;
    }

    pub(crate) fn handle(&self, event: &str, handler: Erased) {
        self.settings
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .handlers
            .insert(event.to_string(), handler);
    }
}

pub(crate) fn add(name: &str, kind: Kind) -> Arc<Channel> {
    let channel = Arc::new(Channel {
        pattern: Pattern::new(name),
        kind,
        settings: RwLock::default(),
    });

    CHANNELS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Arc::clone(&channel));
    channel
}

/// The channel of a name without its prefix, with the parameters of the name.
pub(crate) fn find(name: &str) -> Option<(Arc<Channel>, Params)> {
    if !is_name(name) {
        return None;
    }

    CHANNELS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(|channel| Some((Arc::clone(channel), channel.pattern.read(name)?)))
        .max_by_key(|(channel, _)| channel.pattern.weight())
}
