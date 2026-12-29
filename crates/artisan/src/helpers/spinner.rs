use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use athenna_common::{Color, Style};
use athenna_logger::Stream;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::output;

/// The frames of a spinner and the time of each one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frames(&'static [&'static str], u64);

/// `dots` of `ora`.
pub(crate) const DOTS: Frames = Frames(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], 80);

/// `arrow` of `ora`, for the tasks.
pub(crate) const ARROW: Frames = Frames(&["←", "↖", "↑", "↗", "→", "↘", "↓", "↙"], 100);

/// A spinner in `stderr` while something runs, from `self.logger.spinner()`.
///
/// Out of a terminal it draws no frames: `start()` writes `- text` and the end writes its
/// symbol and text, as `ora` does. With the driver `null` in the channel `console`, it
/// writes nothing.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
///
/// // In a command, it is `self.logger`.
/// fn download(logger: &CommandLogger) {
///     let spinner = logger.spinner("Downloading the files");
///
///     spinner.start();
///     // ...
///     spinner.text("Downloaded 7 files").succeed();
/// }
/// ```
#[derive(Debug)]
pub struct Spinner {
    frames: Frames,
    text: Mutex<String>,
    bar: Mutex<Option<ProgressBar>>,
}

impl Spinner {
    pub(crate) fn new(text: impl Into<String>, frames: Frames) -> Self {
        Self {
            frames,
            text: Mutex::new(text.into()),
            bar: Mutex::new(None),
        }
    }

    /// Start to spin.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn start(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start();
    /// }
    /// ```
    pub fn start(&self) -> &Self {
        let text = self.current();

        if !output::live(Stream::Stderr) {
            if !text.is_empty() {
                output::write(Stream::Stderr, &format!("- {text}"));
            }

            return self;
        }

        let Frames(frames, interval) = self.frames;
        let bar = ProgressBar::with_draw_target(None, ProgressDrawTarget::stderr());
        let mut ticks = frames.to_vec();

        // The last string of `tick_strings` is the frame of the end.
        ticks.push(" ");
        bar.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {wide_msg}")
                .unwrap_or_else(|_| ProgressStyle::default_spinner())
                .tick_strings(&ticks),
        );
        bar.set_message(text);
        bar.enable_steady_tick(Duration::from_millis(interval));

        if let Some(old) = self.bar().replace(bar) {
            old.finish_and_clear();
        }

        self
    }

    /// Change the text, while it spins or before the end.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn progress(logger: &CommandLogger) {
    ///     let spinner = logger.spinner("Step 1 of 2");
    ///
    ///     spinner.start();
    ///     spinner.text("Step 2 of 2");
    /// }
    /// ```
    pub fn text(&self, text: impl Into<String>) -> &Self {
        let text = text.into();

        if let Some(bar) = self.bar().as_ref() {
            bar.set_message(text.clone());
        }

        *self.text.lock().unwrap_or_else(PoisonError::into_inner) = text;
        self
    }

    /// Stop with a green `✔` and the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn done(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().text("Loaded").succeed();
    /// }
    /// ```
    pub fn succeed(&self) {
        self.stop_with("✔", Color::green());
    }

    /// Stop with a red `✖` and the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn failed(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().text("It failed").fail();
    /// }
    /// ```
    pub fn fail(&self) {
        self.stop_with("✖", Color::red());
    }

    /// Stop with a yellow `⚠` and the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn slow(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().text("It was slow").warn();
    /// }
    /// ```
    pub fn warn(&self) {
        self.stop_with("⚠", Color::yellow());
    }

    /// Stop with a blue `ℹ` and the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn note(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().text("Nothing to load").info();
    /// }
    /// ```
    pub fn info(&self) {
        self.stop_with("ℹ", Color::style().blue());
    }

    /// Stop with a symbol of your own and the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn skipped(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().stop_and_persist("→");
    /// }
    /// ```
    pub fn stop_and_persist(&self, symbol: impl AsRef<str>) {
        self.clear();

        let text = self.current();
        let symbol = symbol.as_ref();
        let line = match (symbol.is_empty(), text.is_empty()) {
            (true, _) => text,
            (false, true) => symbol.to_string(),
            (false, false) => format!("{symbol} {text}"),
        };

        output::write(Stream::Stderr, &line);
    }

    /// Stop and erase the spinner, without a line.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn cancel(logger: &CommandLogger) {
    ///     logger.spinner("Loading").start().stop();
    /// }
    /// ```
    pub fn stop(&self) {
        self.clear();
    }

    fn stop_with(&self, symbol: &str, style: Style) {
        self.stop_and_persist(style.paint(symbol));
    }

    fn clear(&self) {
        if let Some(bar) = self.bar().take() {
            bar.finish_and_clear();
        }
    }

    fn current(&self) -> String {
        self.text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn bar(&self) -> std::sync::MutexGuard<'_, Option<ProgressBar>> {
        self.bar.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A spinner that is dropped while it spins is erased.
impl Drop for Spinner {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A spinner while a future runs, from `self.logger.promise_spinner()`. `.await` runs it:
/// it ends with `✔` when the future gives `Ok`, and with `✖` when it gives `Err`.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
/// use athenna_common::prelude::*;
///
/// async fn migrate() -> Result<u32> {
///     Ok(7)
/// }
///
/// // In a command, it is `self.logger`.
/// async fn run(logger: &CommandLogger) -> Result<()> {
///     let count = logger
///         .promise_spinner(migrate())
///         .text("Running the migrations")
///         .success_text("The migrations ran")
///         .fail_text("A migration failed")
///         .await?;
///
///     assert_eq!(count, 7);
///     Ok(())
/// }
/// ```
#[derive(Debug)]
#[must_use = "a promise spinner does nothing until `.await`"]
pub struct PromiseSpinner<F> {
    future: Pin<Box<F>>,
    spinner: Spinner,
    success: Option<String>,
    failure: Option<String>,
    started: bool,
}

impl<F> PromiseSpinner<F> {
    pub(crate) fn new(future: F) -> Self {
        Self {
            future: Box::pin(future),
            spinner: Spinner::new("", DOTS),
            success: None,
            failure: None,
            started: false,
        }
    }

    /// The text while it spins.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn run(logger: &CommandLogger) -> Result<()> {
    ///     logger.promise_spinner(async { Ok::<_, Exception>(()) }).text("Loading").await
    /// }
    /// ```
    pub fn text(self, text: impl Into<String>) -> Self {
        self.spinner.text(text);
        self
    }

    /// The text of the end with `Ok`, instead of the one while it spins.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn run(logger: &CommandLogger) -> Result<()> {
    ///     logger
    ///         .promise_spinner(async { Ok::<_, Exception>(()) })
    ///         .text("Loading")
    ///         .success_text("Loaded")
    ///         .await
    /// }
    /// ```
    pub fn success_text(mut self, text: impl Into<String>) -> Self {
        self.success = Some(text.into());
        self
    }

    /// The text of the end with `Err`, instead of the one while it spins.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn run(logger: &CommandLogger) -> Result<()> {
    ///     logger
    ///         .promise_spinner(async { Ok::<_, Exception>(()) })
    ///         .text("Loading")
    ///         .fail_text("It failed")
    ///         .await
    /// }
    /// ```
    pub fn fail_text(mut self, text: impl Into<String>) -> Self {
        self.failure = Some(text.into());
        self
    }
}

impl<F, T, E> Future for PromiseSpinner<F>
where
    F: Future<Output = Result<T, E>>,
{
    type Output = Result<T, E>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();

        if !this.started {
            this.started = true;
            this.spinner.start();
        }

        let Poll::Ready(result) = this.future.as_mut().poll(context) else {
            return Poll::Pending;
        };
        let text = if result.is_ok() {
            this.success.take()
        } else {
            this.failure.take()
        };

        if let Some(text) = text {
            this.spinner.text(text);
        }

        if result.is_ok() {
            this.spinner.succeed();
        } else {
            this.spinner.fail();
        }

        Poll::Ready(result)
    }
}
