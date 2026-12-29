use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::{Exception, Result, sleep};

/// Try again when something fails, waiting a little more each time.
///
/// It needs Tokio, and panics without it. An Athenna application already runs inside of
/// it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// # async fn send_invoice() -> Result<u8> { Ok(1) }
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// let invoice = Retry::build()
///     .set_timeout(10.minutes())
///     .set_max_delay(30.seconds())
///     .when_error(|error| error.status == 429)
///     .retry(async || send_invoice().await)
///     .await?;
/// # assert_eq!(invoice, 1);
/// # Ok(())
/// # }
/// ```
pub struct Retry;

impl Retry {
    /// Start with the default limits: 1 minute in total, and at most 100 milliseconds
    /// between two attempts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let retrier = Retry::build().when_error(|error| error.status == 503);
    /// ```
    pub fn build() -> RetryBuilder {
        RetryBuilder {
            timeout: Duration::from_secs(60),
            max_delay: Duration::from_millis(100),
            concurrency: 1000,
        }
    }
}

/// The limits of the attempts. See [`Retry::build`].
#[derive(Debug, Clone)]
#[must_use = "nothing happens until `.when_error(...).retry(...)`"]
pub struct RetryBuilder {
    timeout: Duration,
    max_delay: Duration,
    concurrency: usize,
}

impl RetryBuilder {
    /// Choose for how long to try, counting from the first failure.
    ///
    /// It does not stop an attempt that never ends. For that, use
    /// [`Timeout`](crate::Timeout) inside of it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let builder = Retry::build().set_timeout(10.minutes());
    /// ```
    pub fn set_timeout(mut self, time: Duration) -> Self {
        self.timeout = time;
        self
    }

    /// Choose the longest wait between two attempts.
    ///
    /// The first waits are very short, and they grow until this limit. For an API of
    /// someone else, choose at least some seconds.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let builder = Retry::build().set_max_delay(30.seconds());
    /// ```
    pub fn set_max_delay(mut self, time: Duration) -> Self {
        self.max_delay = time;
        self
    }

    /// Choose how many calls to [`retry`](Retrier::retry) can happen at the same time.
    ///
    /// The others wait for their turn. It only matters when the same [`Retrier`] is
    /// used more than once.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let builder = Retry::build().set_concurrency(10);
    /// ```
    pub fn set_concurrency(mut self, amount: usize) -> Self {
        self.concurrency = amount;
        self
    }

    /// Choose which errors deserve another attempt. The others are returned at once.
    ///
    /// Do not accept every error: a request with a wrong field fails the same way every
    /// time.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let retrier = Retry::build().when_error(|error| error.status >= 500);
    /// ```
    pub fn when_error<Check>(self, check: Check) -> Retrier<Check>
    where
        Check: Fn(&Exception) -> bool,
    {
        let permits = self.concurrency.clamp(1, Semaphore::MAX_PERMITS);

        Retrier {
            running: Semaphore::new(permits),
            options: self,
            check,
            counts: Counts::default(),
        }
    }
}

/// Ready to try something as many times as needed. See [`Retry::build`].
#[derive(Debug)]
pub struct Retrier<Check> {
    options: RetryBuilder,
    running: Semaphore,
    check: Check,
    counts: Counts,
}

/// What `retrying()`, `pending()` and `working()` read.
#[derive(Debug, Default)]
struct Counts {
    retrying: AtomicUsize,
    pending: AtomicUsize,
    working: AtomicUsize,
}

/// One more in a count while it lives. A call that is dropped in the middle, as one of
/// `Timeout`, takes it back too.
struct Counting<'a>(&'a AtomicUsize);

impl<'a> Counting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);

        Self(count)
    }
}

impl Drop for Counting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl<Check: Fn(&Exception) -> bool> Retrier<Check> {
    /// Run a function until it works, or until the time ends.
    ///
    /// The function runs again from the start, so it must be safe to repeat. Think of
    /// what happens if a payment worked and only its answer was lost.
    ///
    /// To stop it before the time, drop it: with [`Timeout`](crate::Timeout), or
    /// `tokio::select!`. No other attempt starts.
    ///
    /// # Errors
    ///
    /// Returns the first error when the time ends, or the one that
    /// [`when_error`](RetryBuilder::when_error) did not accept.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::atomic::{AtomicU8, Ordering};
    ///
    /// use athenna_common::prelude::*;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let attempts = AtomicU8::new(0);
    ///
    /// let result = Retry::build()
    ///     .when_error(|error| error.status == 503)
    ///     .retry(async || match attempts.fetch_add(1, Ordering::Relaxed) {
    ///         0 => Err(Exception::new("busy").status(503)),
    ///         _ => Ok("sent"),
    ///     })
    ///     .await?;
    ///
    /// assert_eq!(result, "sent");
    /// # Ok(())
    /// # }
    /// ```
    pub async fn retry<T, Attempt>(&self, mut attempt: impl FnMut() -> Attempt) -> Result<T>
    where
        Attempt: Future<Output = Result<T>>,
    {
        let pending = Counting::new(&self.counts.pending);
        // It only fails when the semaphore is closed, and nothing closes this one.
        let _running = self.running.acquire().await.ok();

        drop(pending);

        let _working = Counting::new(&self.counts.working);
        let mut first: Option<(Instant, Exception)> = None;

        loop {
            let error = match attempt().await {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };

            if !(self.check)(&error) {
                return Err(error);
            }

            let (started, _) = first.get_or_insert_with(|| (Instant::now(), error));
            let elapsed = started.elapsed();
            let delay = elapsed.max(Duration::from_millis(1)).mul_f64(1.2);
            let delay = delay.min(self.options.max_delay);

            // Waiting for an attempt that will not happen would only delay the error.
            if elapsed + delay > self.options.timeout
                && let Some((_, error)) = first.take()
            {
                return Err(error);
            }

            let _retrying = Counting::new(&self.counts.retrying);

            sleep(delay).await;
        }
    }

    /// How many calls wait for their next attempt.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let retrier = Retry::build().when_error(|error| error.status == 503);
    ///
    /// assert_eq!(retrier.retrying(), 0);
    /// ```
    pub fn retrying(&self) -> usize {
        self.counts.retrying.load(Ordering::Relaxed)
    }

    /// How many calls did not start yet, because of the limit of
    /// [`set_concurrency`](RetryBuilder::set_concurrency).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let retrier = Retry::build().set_concurrency(3).when_error(|error| error.status == 503);
    ///
    /// assert_eq!(retrier.pending(), 0);
    /// ```
    pub fn pending(&self) -> usize {
        self.counts.pending.load(Ordering::Relaxed)
    }

    /// How many calls started and did not end yet, waiting or not for their next attempt.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let retrier = Retry::build().when_error(|error| error.status == 503);
    ///
    /// assert_eq!(retrier.working(), 0);
    /// ```
    pub fn working(&self) -> usize {
        self.counts.working.load(Ordering::Relaxed)
    }
}
