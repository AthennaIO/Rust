use std::future::IntoFuture;
use std::panic::Location;
use std::time::Duration;

use crate::{CommonError, Exception, Result};

/// Stop waiting for something that takes too long.
///
/// When the time ends, the work is canceled: it stops at its current `.await` and never
/// continues. What it already sent, such as a request, is not undone.
///
/// It needs Tokio, and panics without it. An Athenna application already runs inside of
/// it.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// async fn find_photo(phone: &str) -> Result<Option<String>> {
///     sleep(1.minutes()).await;
///
///     Ok(Some(format!("https://photos.com/{phone}")))
/// }
///
/// # #[tokio::main(flavor = "current_thread", start_paused = true)]
/// # async fn main() -> Result<()> {
/// let photo = Timeout::when(find_photo("5511912345678"))
///     .after(5.seconds())
///     .on_timeout(|| None)
///     .on_error(|_| None)
///     .race()
///     .await?;
///
/// assert_eq!(photo, None);
/// # Ok(())
/// # }
/// ```
///
/// When the result is not an `Option`, but nothing is a good answer for a failure, end
/// with `.ok()`:
///
/// ```
/// # use athenna_common::prelude::*;
/// # async fn find_status(phone: &str) -> Result<String> { sleep(1.hours()).await; Ok(phone.to_string()) }
/// # #[tokio::main(flavor = "current_thread", start_paused = true)]
/// # async fn main() {
/// let status = Timeout::when(find_status("5511912345678")).after(5.seconds()).race().await.ok();
///
/// assert_eq!(status, None);
/// # }
/// ```
pub struct Timeout;

impl Timeout {
    /// Choose what may take too long. It can be any `async` function that returns a
    /// `Result`, or something that is awaited directly, such as a command of `Exec`.
    ///
    /// It only starts in [`race`](TimeoutBuilder::race). With an `async` block, end it with
    /// `Ok::<_, Exception>(value)`, so the compiler knows the type of the error.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # async fn fetch() -> Result<u8> { Ok(1) }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let result = Timeout::when(fetch()).after(5.seconds()).race().await?;
    ///
    /// assert_eq!(result, 1);
    /// # Ok(())
    /// # }
    /// ```
    pub fn when<Work: IntoFuture>(work: Work) -> TimeoutWork<Work::IntoFuture> {
        TimeoutWork {
            work: work.into_future(),
        }
    }
}

/// Something that may take too long, still without a limit. See [`Timeout::when`].
#[must_use = "nothing happens until `.race().await`"]
pub struct TimeoutWork<Work> {
    work: Work,
}

impl<Work> TimeoutWork<Work> {
    /// Choose how long to wait.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # async fn fetch() -> Result<u8> { sleep(1.hours()).await; Ok(1) }
    /// # #[tokio::main(flavor = "current_thread", start_paused = true)]
    /// # async fn main() {
    /// let result = Timeout::when(fetch()).after(5.seconds()).race().await;
    ///
    /// assert_eq!(result.unwrap_err().code, "E_TIMEOUT");
    /// # }
    /// ```
    pub fn after<'a, T, E>(self, time: Duration) -> TimeoutBuilder<'a, Work, T>
    where
        Work: Future<Output = Result<T, E>>,
    {
        TimeoutBuilder {
            work: self.work,
            time,
            on_timeout: None,
            on_error: None,
        }
    }
}

type OnTimeout<'a, T> = Box<dyn FnOnce() -> T + Send + 'a>;
type OnError<'a, T> = Box<dyn FnOnce(Exception) -> T + Send + 'a>;

/// Something with a time limit. See [`Timeout::when`].
#[must_use = "nothing happens until `.race().await`"]
pub struct TimeoutBuilder<'a, Work, T> {
    work: Work,
    time: Duration,
    on_timeout: Option<OnTimeout<'a, T>>,
    on_error: Option<OnError<'a, T>>,
}

impl<'a, Work, T, E> TimeoutBuilder<'a, Work, T>
where
    Work: Future<Output = Result<T, E>>,
    Exception: From<E>,
{
    /// Choose the value to use when the time ends.
    ///
    /// Without it, the result is an error with the code `E_TIMEOUT`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # async fn list_tags() -> Result<Vec<String>> { sleep(1.hours()).await; Ok(vec![]) }
    /// # #[tokio::main(flavor = "current_thread", start_paused = true)]
    /// # async fn main() -> Result<()> {
    /// let tags = Timeout::when(list_tags())
    ///     .after(5.seconds())
    ///     .on_timeout(|| vec![])
    ///     .race()
    ///     .await?;
    ///
    /// assert!(tags.is_empty());
    /// # Ok(())
    /// # }
    /// ```
    pub fn on_timeout(mut self, value: impl FnOnce() -> T + Send + 'a) -> Self {
        self.on_timeout = Some(Box::new(value));
        self
    }

    /// Choose the value to use when the work fails before the time ends.
    ///
    /// Write the error in a log here, or nobody will know about it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # async fn count() -> Result<u8> { Err(Exception::new("no connection")) }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let total = Timeout::when(count())
    ///     .after(5.seconds())
    ///     .on_error(|error| {
    ///         eprintln!("{error:?}");
    ///         0
    ///     })
    ///     .race()
    ///     .await?;
    ///
    /// assert_eq!(total, 0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn on_error(mut self, value: impl FnOnce(Exception) -> T + Send + 'a) -> Self {
        self.on_error = Some(Box::new(value));
        self
    }

    /// Start, and wait for the first of the two: the result or the end of the time.
    ///
    /// # Errors
    ///
    /// Fails when the time ends without [`on_timeout`](TimeoutBuilder::on_timeout), or
    /// when the work fails without [`on_error`](TimeoutBuilder::on_error).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # async fn fetch() -> Result<u8> { Ok(1) }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() {
    /// assert!(Timeout::when(fetch()).after(5.seconds()).race().await.is_ok());
    /// # }
    /// ```
    #[track_caller]
    pub fn race(self) -> impl Future<Output = Result<T>> {
        let caller = Location::caller();

        async move {
            match tokio::time::timeout(self.time, self.work).await {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(error)) => {
                    let here = Location::caller();
                    let mut exception = Exception::from(error);

                    // Another file means that the error was already an `Exception`, with
                    // a better line than the one of the caller.
                    if exception.location.file() == here.file() {
                        exception.location = caller;
                    }

                    match self.on_error {
                        Some(value) => Ok(value(exception)),
                        None => Err(exception),
                    }
                }
                Err(_) => match self.on_timeout {
                    Some(value) => Ok(value()),
                    None => Err(time_is_over(caller, self.time)),
                },
            }
        }
    }
}

fn time_is_over(caller: &'static Location<'static>, time: Duration) -> Exception {
    let mut exception = Exception::from(CommonError::Timeout(time));

    exception.location = caller;
    exception
}
