//! The WebSockets that the application answers, as routes of `athenna-http`.

pub(crate) mod config;
pub(crate) mod handler;
mod handshake;
pub(crate) mod route;
mod serve;
#[cfg(feature = "testing")]
pub(crate) mod testing;
