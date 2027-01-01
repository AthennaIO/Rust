//! What is between hyper and a connection: how an answer is written, and the time that the
//! headers of a request have.

use std::cell::RefCell;
use std::io::{self, IoSlice};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use hyper::rt::{Read, ReadBufCursor, Sleep, Timer, Write};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

/// The biggest answer that is joined. Copying a bigger one costs more than it saves.
const SMALL: usize = 4 * 1024;

thread_local! {
    /// The bytes of the answer that is being written.
    static JOINED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// A connection that writes a small answer, its headers and its body, as one piece. The
/// system sends one piece with less work than a list of them.
pub(crate) struct Wire(TokioIo<TcpStream>);

impl Wire {
    pub(crate) fn new(stream: TcpStream) -> Self {
        Self(TokioIo::new(stream))
    }
}

impl Read for Wire {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(context, buffer)
    }
}

impl Write for Wire {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        pieces: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let stream = Pin::new(&mut self.0);

        if pieces.iter().map(|piece| piece.len()).sum::<usize>() > SMALL {
            return stream.poll_write_vectored(context, pieces);
        }

        JOINED.with_borrow_mut(|joined| {
            joined.clear();

            for piece in pieces {
                joined.extend_from_slice(piece);
            }

            stream.poll_write(context, joined)
        })
    }

    fn is_write_vectored(&self) -> bool {
        self.0.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

/// The timer of `http.header_timeout`. Each request has a new deadline, and nearly none
/// reaches it, so the alarm of the one before stays and only moves when it rings.
#[derive(Clone, Copy)]
pub(crate) struct HeaderTimer;

impl Timer for HeaderTimer {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Sleep>> {
        self.sleep_until(self.now() + duration)
    }

    fn sleep_until(&self, deadline: Instant) -> Pin<Box<dyn Sleep>> {
        Box::pin(Deadline {
            until: deadline.into(),
            alarm: Box::pin(tokio::time::sleep_until(deadline.into())),
            waker: None,
        })
    }

    fn now(&self) -> Instant {
        tokio::time::Instant::now().into()
    }

    fn reset(&self, sleep: &mut Pin<Box<dyn Sleep>>, deadline: Instant) {
        if let Some(sleep) = sleep.as_mut().downcast_mut_pin::<Deadline>() {
            sleep.get_mut().until = deadline.into();
        } else {
            *sleep = self.sleep_until(deadline);
        }
    }
}

/// Waits for a deadline that may move.
struct Deadline {
    until: tokio::time::Instant,
    /// Rings at the deadline, or before it when the deadline moved.
    alarm: Pin<Box<tokio::time::Sleep>>,
    /// Who the alarm wakes.
    waker: Option<Waker>,
}

impl Sleep for Deadline {}

impl Future for Deadline {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();

        loop {
            let rings_in_time = this.alarm.deadline() <= this.until;

            if rings_in_time
                && !this.alarm.is_elapsed()
                && this
                    .waker
                    .as_ref()
                    .is_some_and(|waker| waker.will_wake(context.waker()))
            {
                return Poll::Pending;
            }

            if !rings_in_time {
                this.alarm.as_mut().reset(this.until);
            }

            if this.alarm.as_mut().poll(context).is_pending() {
                this.waker = Some(context.waker().clone());

                return Poll::Pending;
            }

            if this.alarm.deadline() >= this.until {
                return Poll::Ready(());
            }

            this.alarm.as_mut().reset(this.until);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A time that no test takes.
    const LONG: Duration = Duration::from_secs(60);

    #[tokio::test(start_paused = true)]
    async fn a_deadline_that_moved_ends_at_the_new_one() {
        let timer = HeaderTimer;
        let began = timer.now();
        let mut sleep = timer.sleep(Duration::from_secs(10));

        // The alarm of the first deadline is on when it moves.
        assert!(
            tokio::time::timeout(Duration::from_secs(4), &mut sleep)
                .await
                .is_err()
        );
        timer.reset(&mut sleep, began + Duration::from_secs(25));
        assert!(
            tokio::time::timeout(Duration::from_secs(20), &mut sleep)
                .await
                .is_err()
        );
        tokio::time::timeout(LONG, &mut sleep).await.unwrap();

        assert_eq!((timer.now() - began).as_secs(), 25);
    }

    #[tokio::test(start_paused = true)]
    async fn a_deadline_may_come_closer_or_start_again_after_its_end() {
        let timer = HeaderTimer;
        let began = timer.now();
        let mut sleep = timer.sleep(Duration::from_secs(30));

        assert!(
            tokio::time::timeout(Duration::from_secs(1), &mut sleep)
                .await
                .is_err()
        );
        timer.reset(&mut sleep, began + Duration::from_secs(5));
        tokio::time::timeout(LONG, &mut sleep).await.unwrap();
        assert_eq!((timer.now() - began).as_secs(), 5);

        timer.reset(&mut sleep, began + Duration::from_secs(12));
        tokio::time::timeout(LONG, &mut sleep).await.unwrap();
        assert_eq!((timer.now() - began).as_secs(), 12);
    }
}
