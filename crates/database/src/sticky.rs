//! The reads that stay on the primary after a write of the same request, or command: a
//! replica may not have the write yet.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

tokio::task_local! {
    /// The connections that the request, or the command, wrote to.
    static WROTE: Arc<Mutex<Vec<String>>>;
}

/// Run a request, or a command, whose reads stay on the primary after a write.
pub(crate) fn scope<F: Future>(future: F) -> impl Future<Output = F::Output> {
    WROTE.scope(Arc::default(), future)
}

/// The request, or the command, wrote to the connection.
pub(crate) fn wrote(connection: &str) {
    let _ = WROTE.try_with(|wrote| {
        let mut wrote = wrote.lock().unwrap_or_else(PoisonError::into_inner);

        if !wrote.iter().any(|name| name == connection) {
            wrote.push(connection.into());
        }
    });
}

/// Whether the request, or the command, wrote to the connection.
pub(crate) fn stuck(connection: &str) -> bool {
    WROTE
        .try_with(|wrote| {
            wrote
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .any(|name| name == connection)
        })
        .unwrap_or(false)
}
