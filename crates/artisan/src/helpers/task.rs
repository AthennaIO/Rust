use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use athenna_common::{Color, Result};

use crate::ArtisanError;
use crate::helpers::spinner::{ARROW, Spinner};

type Work<'a> = Box<
    dyn FnOnce(TaskManager) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> + Send + 'a,
>;

/// Steps that run one after the other, each with a spinner, from `self.logger.task()`.
///
/// Each step receives its [`TaskManager`] and ends with `task.complete()` or `task.fail()`.
/// The steps after a failed one do not run. A step may read the fields of the command.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
/// use athenna_common::prelude::*;
///
/// async fn delete_old_files() -> Result<()> {
///     Ok(())
/// }
///
/// // In a command, it is `self.logger`.
/// async fn build(logger: &CommandLogger) -> Result<()> {
///     logger
///         .task()
///         .add("Check the folder", async |task| {
///             task.complete();
///             Ok(())
///         })
///         .add_promise("Delete the old files", async || delete_old_files().await)
///         .run()
///         .await
/// }
/// ```
#[must_use = "the steps run only with `.run().await`"]
pub struct Task<'a> {
    steps: Vec<(String, Work<'a>)>,
}

impl std::fmt::Debug for Task<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let titles: Vec<&String> = self.steps.iter().map(|(title, _)| title).collect();

        formatter
            .debug_struct("Task")
            .field("steps", &titles)
            .finish()
    }
}

impl<'a> Task<'a> {
    pub(crate) fn new() -> Self {
        Self { steps: Vec::new() }
    }

    /// Add a step that says how it ended, with `task.complete()` or `task.fail()`. An error
    /// of the step fails it and stops the others.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn seed(logger: &CommandLogger, count: u32) -> Result<()> {
    ///     logger
    ///         .task()
    ///         .add("Seed the users", async |task| {
    ///             task.message(format!("{count} users")).complete();
    ///             Ok(())
    ///         })
    ///         .run()
    ///         .await
    /// }
    /// ```
    pub fn add<Step, Fut>(mut self, title: impl Into<String>, step: Step) -> Self
    where
        Step: FnOnce(TaskManager) -> Fut + Send + 'a,
        Fut: Future<Output = Result<()>> + Send + 'a,
    {
        self.steps
            .push((title.into(), Box::new(move |task| Box::pin(step(task)))));
        self
    }

    /// Add a step that completes when it gives `Ok`, and fails with its error otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn compile() -> Result<()> {
    ///     Ok(())
    /// }
    ///
    /// async fn build(logger: &CommandLogger) -> Result<()> {
    ///     logger.task().add_promise("Compile", async || compile().await).run().await
    /// }
    /// ```
    pub fn add_promise<Step, Fut>(self, title: impl Into<String>, step: Step) -> Self
    where
        Step: FnOnce() -> Fut + Send + 'a,
        Fut: Future<Output = Result<()>> + Send + 'a,
    {
        self.add(title, async move |task: TaskManager| {
            step().await?;
            task.complete();
            Ok(())
        })
    }

    /// Run the steps, in order, until one fails.
    ///
    /// # Errors
    ///
    /// The error of a step, or an error when a step ends without `complete()` or `fail()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use athenna_common::prelude::*;
    ///
    /// async fn build(logger: &CommandLogger) -> Result<()> {
    ///     logger.task().add_promise("Compile", async || Ok(())).run().await
    /// }
    /// ```
    pub async fn run(self) -> Result<()> {
        let titles: Vec<String> = self.steps.iter().map(|(title, _)| title.clone()).collect();

        for (index, (title, step)) in self.steps.into_iter().enumerate() {
            let next = titles[index + 1..]
                .iter()
                .map(|title| Color::dim().paint(format!("→ {title}")))
                .collect::<Vec<_>>()
                .join("\n");
            let task = TaskManager::new(title.clone(), next);

            task.start();

            let result = step(task.clone()).await;

            match (result, task.status()) {
                (Err(error), status) => {
                    if status == TaskStatus::Running {
                        task.message(error.to_string()).fail();
                    }

                    return Err(error);
                }
                (Ok(()), TaskStatus::Running) => {
                    task.spinner.stop();

                    return Err(ArtisanError::RunningTask { title }.into());
                }
                (Ok(()), TaskStatus::Failed) => break,
                (Ok(()), _) => {}
            }
        }

        Ok(())
    }
}

/// How a step is going, from [`TaskManager::status()`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TaskStatus {
    /// It did not start.
    Idle,
    /// It is running.
    Running,
    /// It ended with `fail()`.
    Failed,
    /// It ended with `complete()`.
    Completed,
}

#[derive(Debug)]
struct State {
    status: TaskStatus,
    message: Option<String>,
}

/// One step of a [`Task`], which the step receives to say how it ended.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
/// use athenna_common::prelude::*;
///
/// async fn check(logger: &CommandLogger) -> Result<()> {
///     logger
///         .task()
///         .add("Check the disk", async |task| {
///             task.message("12 GB free").complete();
///             Ok(())
///         })
///         .run()
///         .await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct TaskManager {
    title: String,
    next: String,
    started: Instant,
    spinner: Arc<Spinner>,
    state: Arc<Mutex<State>>,
}

impl TaskManager {
    fn new(title: String, next: String) -> Self {
        let text = if next.is_empty() {
            title.clone()
        } else {
            format!("{title}\n{next}")
        };

        Self {
            title,
            next,
            started: Instant::now(),
            spinner: Arc::new(Spinner::new(text, ARROW)),
            state: Arc::new(Mutex::new(State {
                status: TaskStatus::Idle,
                message: None,
            })),
        }
    }

    fn start(&self) {
        self.state().status = TaskStatus::Running;
        self.spinner.start();
    }

    /// A text written under the title when the step ends.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TaskManager;
    ///
    /// fn done(task: TaskManager) {
    ///     task.message("7 users").complete();
    /// }
    /// ```
    pub fn message(&self, text: impl Into<String>) -> &Self {
        self.state().message = Some(text.into());
        self
    }

    /// End the step with a green arrow and the time it took.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TaskManager;
    ///
    /// fn done(task: TaskManager) {
    ///     task.complete();
    /// }
    /// ```
    pub fn complete(&self) {
        let message = self.end(TaskStatus::Completed);
        let message = message
            .map(|text| format!("\n  {}", Color::dim().paint(text)))
            .unwrap_or_default();

        self.spinner
            .text(format!("{} {}{message}", self.title, self.time()));
        self.spinner.stop_and_persist(Color::green().paint("→"));
    }

    /// End the step with a red arrow, and stop the steps after it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::TaskManager;
    ///
    /// fn failed(task: TaskManager) {
    ///     task.message("The disk is full").fail();
    /// }
    /// ```
    pub fn fail(&self) {
        let message = self.end(TaskStatus::Failed);
        let message = message
            .map(|text| format!("\n  {}", Color::red().paint(text)))
            .unwrap_or_default();
        let next = if self.next.is_empty() {
            String::new()
        } else {
            format!("\n{}", self.next)
        };

        self.spinner
            .text(format!("{} {} {message}{next}", self.title, self.time()));
        self.spinner.stop_and_persist(Color::red().paint("→"));
    }

    /// How the step is going.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::{TaskManager, TaskStatus};
    ///
    /// fn done(task: TaskManager) {
    ///     task.complete();
    ///
    ///     assert_eq!(task.status(), TaskStatus::Completed);
    /// }
    /// ```
    pub fn status(&self) -> TaskStatus {
        self.state().status
    }

    fn end(&self, status: TaskStatus) -> Option<String> {
        let mut state = self.state();

        state.status = status;
        state.message.take()
    }

    fn time(&self) -> String {
        Color::dim().paint(format!("{}ms", self.started.elapsed().as_millis()))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
