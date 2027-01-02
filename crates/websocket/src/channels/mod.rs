//! The channels: groups of connections with a name, in the protocol of Pusher.

#[cfg(not(feature = "redis"))]
#[path = "alone.rs"]
mod cluster;
#[cfg(feature = "redis")]
mod cluster;
mod connection;
pub(crate) mod context;
mod grant;
mod hub;
mod identify;
pub(crate) mod join;
pub(crate) mod member;
pub(crate) mod on;
mod owner;
mod pattern;
mod protocol;
mod registry;
pub(crate) mod route;
pub(crate) mod send;
mod session;
#[cfg(feature = "testing")]
pub(crate) mod testing;

/// Who may enter a channel, and who is seen in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Public,
    Private,
    Presence,
}

impl Kind {
    /// What Pusher writes before the name.
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Public => "",
            Self::Private => "private-",
            Self::Presence => "presence-",
        }
    }

    pub(crate) fn wire(self, name: &str) -> String {
        format!("{}{name}", self.prefix())
    }
}
