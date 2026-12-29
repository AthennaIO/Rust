//! Wait for some time.
//!
//! The `async` functions need Tokio, and panic without it. An Athenna application already
//! runs inside of it.

use std::thread;
use std::time::Duration;

/// Wait without blocking: other requests and tasks continue in the meantime.
///
/// Without `.await`, nothing happens.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread", start_paused = true)]
/// # async fn main() {
/// sleep(500.milliseconds()).await;
/// sleep(1.minutes() + 30.seconds()).await;
/// # }
/// ```
pub async fn sleep(time: Duration) {
    tokio::time::sleep(time).await;
}

/// Wait while a condition is true, and check it again every `time`.
///
/// The condition is checked before the first wait. It has no limit, so use
/// [`Timeout`](crate::Timeout) when the condition may never change.
///
/// # Examples
///
/// ```
/// use std::sync::atomic::{AtomicU8, Ordering};
///
/// use athenna_common::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread", start_paused = true)]
/// # async fn main() {
/// let pending = AtomicU8::new(3);
///
/// sleep_while(100.milliseconds(), async || pending.fetch_sub(1, Ordering::Relaxed) > 1).await;
///
/// assert_eq!(pending.into_inner(), 0);
/// # }
/// ```
pub async fn sleep_while<Condition>(time: Duration, mut condition: impl FnMut() -> Condition)
where
    Condition: Future<Output = bool>,
{
    while condition().await {
        sleep(time).await;
    }
}

/// Wait and block the thread. Use it only in code that is not `async`.
///
/// Inside an `async` function, it also stops the other requests that share the thread.
/// Use [`sleep`] there.
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// sleep_sync(1.milliseconds());
/// ```
pub fn sleep_sync(time: Duration) {
    thread::sleep(time);
}

/// Block the thread while a condition is true, and check it again every `time`.
///
/// The same warning of [`sleep_sync`] is valid here.
///
/// # Examples
///
/// ```
/// # use athenna_common::prelude::*;
/// let mut pending = 3;
///
/// sleep_while_sync(1.milliseconds(), || {
///     pending -= 1;
///     pending > 0
/// });
///
/// assert_eq!(pending, 0);
/// ```
pub fn sleep_while_sync(time: Duration, mut condition: impl FnMut() -> bool) {
    while condition() {
        sleep_sync(time);
    }
}
