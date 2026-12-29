//! How a render with `.await` waits for the async functions and the async tags of the
//! application.

use std::future::poll_fn;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use tokio::runtime::Handle;
use tokio::sync::Notify;

/// How a render may wait.
#[derive(Clone)]
pub(crate) enum Wait {
    /// It cannot: it is a render with `.sync()`.
    Never,
    /// It has no runtime of Tokio to wait with.
    Here,
    /// It blocks its thread, made for blocking work of Tokio, until it is cancelled.
    Thread(Handle, Arc<Cancel>),
}

/// The error of a render that nobody waits for anymore.
pub(crate) const CANCELLED: &str = "The render was cancelled";

/// Tells a render on a thread of its own that nobody waits for it anymore, so it stops
/// waiting and gives its thread back.
#[derive(Default)]
pub(crate) struct Cancel {
    cancelled: AtomicBool,
    notify: Notify,
}

impl Cancel {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        // Every wait: an async tag waits while its children wait inside it. A wait that
        // starts later sees the flag.
        self.notify.notify_waiters();
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// Wait for a future until the render is cancelled, giving `cancelled` then.
pub(crate) async fn cancellable<O>(
    future: impl Future<Output = O>,
    cancel: &Cancel,
    cancelled: O,
) -> O {
    let mut future = pin!(future);
    let mut notified = pin!(cancel.notify.notified());
    let mut cancelled = Some(cancelled);

    poll_fn(|context| {
        if (cancel.cancelled() || notified.as_mut().poll(context).is_ready())
            && let Some(cancelled) = cancelled.take()
        {
            return Poll::Ready(cancelled);
        }

        future.as_mut().poll(context)
    })
    .await
}

/// Wakes the thread that runs a future, once for each wake.
struct ThreadWaker {
    thread: Thread,
    woken: AtomicBool,
}

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

/// Run a future on this thread until it ends, in the context of the runtime but outside
/// of it, as `Handle::block_on()` would be: the children of an async tag may still wait for
/// an async function with `Handle::block_on()`.
pub(crate) fn drive<F: Future>(handle: &Handle, future: F) -> F::Output {
    let _context = handle.enter();
    let waker = Arc::new(ThreadWaker {
        thread: thread::current(),
        woken: AtomicBool::new(false),
    });
    let as_waker = Waker::from(waker.clone());
    let mut context = Context::from_waker(&as_waker);
    let mut future = pin!(future);

    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }

        // A future driven inside this one parks this thread too: each one waits for its
        // own wake, so none is lost.
        while !waker.woken.swap(false, Ordering::AcqRel) {
            thread::park();
        }
    }
}
