use std::fmt;
use std::future::{Future, IntoFuture};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::counter::Counter;
use crate::{Rule, ThrottleError, Window};

/// One of the ways to call an API, as one of its API keys or one of the services that
/// answer the same thing. A throttle keeps the counters of each target apart and picks one
/// that has room for each call.
///
/// The metadata is what the call needs from the target, as the API key or the service. All
/// the targets of a throttle have the same type of metadata: an enum may hold different
/// services.
///
/// # Examples
///
/// ```
/// use athenna_throttle::{Rule, Target};
///
/// let free = Target::new("free").with_metadata("free-key");
/// let paid = Target::new("paid")
///     .with_metadata("paid-key")
///     .add_rule(Rule::per_day(100_000));
///
/// assert_eq!(paid.metadata(), &"paid-key");
/// ```
pub struct Target<M = ()> {
    pub(crate) id: Arc<str>,
    pub(crate) metadata: Arc<M>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) counter: Option<Counter>,
}

impl Target {
    /// Create a target. The id names its counters in the store, so keep it the same
    /// between deploys: a new id starts from zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Target;
    ///
    /// let target = Target::new("main");
    ///
    /// assert_eq!(target.id(), "main");
    /// ```
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: Arc::from(id.into()),
            metadata: Arc::new(()),
            rules: Vec::new(),
            counter: None,
        }
    }
}

impl<M> Target<M> {
    /// Give the target what a call needs from it, as an API key or a service.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Target;
    ///
    /// let target = Target::new("first").with_metadata(String::from("first-key"));
    ///
    /// assert_eq!(target.metadata(), "first-key");
    /// ```
    pub fn with_metadata<N>(self, metadata: N) -> Target<N> {
        Target {
            id: self.id,
            metadata: Arc::new(metadata),
            rules: self.rules,
            counter: None,
        }
    }

    /// Add a rule of this target. A target with rules of its own ignores the rules of the
    /// throttle.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::{Rule, Target};
    ///
    /// let target = Target::new("paid").add_rule(Rule::per_day(100_000));
    ///
    /// assert_eq!(target.rules(), [Rule::per_day(100_000)]);
    /// ```
    pub fn add_rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Add many rules of this target at once.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::{Rule, Target};
    ///
    /// let target = Target::new("paid").set_rules([Rule::per_minute(600), Rule::per_month(200_000)]);
    ///
    /// assert_eq!(target.rules().len(), 2);
    /// ```
    pub fn set_rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.rules.extend(rules);
        self
    }

    /// The id of the target. Without targets, `schedule()` gives one whose id is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Target;
    ///
    /// assert_eq!(Target::new("main").id(), "main");
    /// ```
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What a call needs from the target.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Target;
    ///
    /// let target = Target::new("main").with_metadata("the-key");
    ///
    /// assert_eq!(target.metadata(), &"the-key");
    /// ```
    pub fn metadata(&self) -> &M {
        &self.metadata
    }

    /// The rules of the target. In the target that `schedule()` gives, the rules of the
    /// throttle when the target has none.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::{Rule, Target};
    ///
    /// let target = Target::new("main").add_rule(Rule::per_second(1));
    ///
    /// assert_eq!(target.rules(), [Rule::per_second(1)]);
    /// ```
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The key of the counters of the target in the store: the key of the throttle, `:` and
    /// the id. Without targets, the key of the throttle.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::NotBound`] for a target that no throttle gave.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api").add_rule(Rule::per_second(1));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// assert_eq!(target.get_key()?, "example_api:main");
    /// # Ok::<(), ThrottleError>(())
    /// ```
    pub fn get_key(&self) -> Result<&str, ThrottleError> {
        Ok(&self.counter()?.key)
    }

    /// How many calls the window still allows, as the throttle counted them.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::WindowNotFound`] when no rule of the target uses the window, and
    /// the errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:get_remaining").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// assert_eq!(target.get_remaining(Window::Month).await?, 200_000);
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn get_remaining(&self, window: Window) -> Result<u64, ThrottleError> {
        self.counter()?.remaining(window).await
    }

    /// When the window frees its oldest calls. Without calls in the window, now.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::WindowNotFound`] when no rule of the target uses the window, and
    /// the errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::SystemTime;
    ///
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:get_reset_at").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// assert!(target.get_reset_at(Window::Month).await? <= SystemTime::now());
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn get_reset_at(&self, window: Window) -> Result<SystemTime, ThrottleError> {
        self.counter()?.reset_at(window).await
    }

    /// Set how many calls the window still allows, as the API says, and keep when it
    /// resets.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::WindowNotFound`] when no rule of the target uses the window, and
    /// the errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:update_remaining").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// target.update_remaining(Window::Month, 1_500).await?;
    ///
    /// assert_eq!(target.get_remaining(Window::Month).await?, 1_500);
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn update_remaining(
        &self,
        window: Window,
        remaining: u64,
    ) -> Result<(), ThrottleError> {
        self.counter()?.update_remaining(window, remaining).await
    }

    /// Set when the window resets, as the API says, and keep how many calls it has. A
    /// window without calls has nothing to move.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::ResetTooFar`] for more than 365 days,
    /// [`ThrottleError::WindowNotFound`] when no rule of the target uses the window, and the
    /// errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:update_reset_at").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// target.update_reset_at(Window::Month, 1.days()).await?;
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn update_reset_at(
        &self,
        window: Window,
        reset_in: Duration,
    ) -> Result<(), ThrottleError> {
        self.counter()?.update_reset_at(window, reset_in).await
    }

    /// Set how many calls the window still allows and, with `.reset_in()`, when it resets,
    /// in one change. This is the safest way to copy the headers of an API, as
    /// `x-ratelimit-remaining` and `x-ratelimit-reset`.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::ResetTooFar`] for a reset more than 365 days ahead,
    /// [`ThrottleError::WindowNotFound`] when no rule of the target uses the window, and the
    /// errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:sync_state").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// target.sync_state(Window::Month, 1_500).reset_in(1.days()).await?;
    ///
    /// assert_eq!(target.get_remaining(Window::Month).await?, 1_500);
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn sync_state(&self, window: Window, remaining: u64) -> SyncState {
        SyncState {
            counter: self.counter().cloned(),
            window,
            remaining,
            reset_in: None,
        }
    }

    fn counter(&self) -> Result<&Counter, ThrottleError> {
        self.counter
            .as_ref()
            .ok_or_else(|| ThrottleError::NotBound {
                id: self.id.to_string(),
            })
    }
}

impl<M> Clone for Target<M> {
    fn clone(&self) -> Self {
        Self {
            id: Arc::clone(&self.id),
            metadata: Arc::clone(&self.metadata),
            rules: self.rules.clone(),
            counter: self.counter.clone(),
        }
    }
}

// The metadata may hold an API key, so it is never written.
impl<M> fmt::Debug for Target<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Target")
            .field("id", &self.id)
            .field("rules", &self.rules)
            .field("key", &self.counter.as_ref().map(|counter| &counter.key))
            .finish_non_exhaustive()
    }
}

/// The change of [`Target::sync_state()`]. Nothing happens until `.await`.
#[derive(Debug)]
#[must_use = "nothing happens until `.await`"]
pub struct SyncState {
    counter: Result<Counter, ThrottleError>,
    window: Window,
    remaining: u64,
    reset_in: Option<Duration>,
}

impl SyncState {
    /// When the window resets, from now, as the API says.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:reset_in").add_rule(Rule::per_minute(600));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// target.sync_state(Window::Minute, 0).reset_in(30.seconds()).await?;
    ///
    /// assert_eq!(target.get_remaining(Window::Minute).await?, 0);
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn reset_in(mut self, time: Duration) -> Self {
        self.reset_in = Some(time);
        self
    }
}

impl IntoFuture for SyncState {
    type Output = Result<(), ThrottleError>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            self.counter?
                .sync(self.window, self.remaining, self.reset_in)
                .await
        })
    }
}
