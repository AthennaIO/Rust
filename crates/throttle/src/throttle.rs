use std::any::Any;
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use athenna_cache::Cache;
use athenna_common::{Exception, Number};
use athenna_config::Config;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::context::Next;
use crate::counter::Counter;
use crate::rule::{Windows, milliseconds};
use crate::state;
use crate::{
    Decision, PendingContext, Reason, RetryContext, Rule, Selection, Target, ThrottleConfig,
    ThrottleError, Window,
};

/// The longest wait before checking the counters again. Another server may free the
/// target before, with `sync_state()`.
const LONGEST_WAIT: u64 = 86_400_000;

type RetryStrategy = dyn Fn(&RetryContext<'_>) -> Decision + Send + Sync;
type OnPending = dyn Fn(&PendingContext) + Send + Sync;

/// Run the calls to an API in the order they arrive, and wait when one of its rules has
/// no room left, up to the [`timeout()`](Throttle::timeout).
///
/// The counters live in a store of the cache, so the servers that share a Redis share
/// them too. The queue, `max_concurrent()` and the turn of the round robin belong to the
/// throttle: its clones share them, and a new throttle has its own.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_throttle::prelude::*;
///
/// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
/// let name = Throttle::build("docs:throttle")
///     .add_rule(Rule::per_second(10))
///     .add_rule(Rule::per_month(200_000))
///     .schedule(async |_| Ok("Ana"))
///     .await?;
///
/// assert_eq!(name, "Ana");
/// # Ok::<(), Exception>(())
/// # })?;
/// # Ok::<(), Exception>(())
/// ```
pub struct Throttle<M = ()> {
    key: Arc<str>,
    store: Option<Arc<str>>,
    rules: Vec<Rule>,
    targets: Vec<Target<M>>,
    windows: Windows,
    selection: Selection,
    jitter: Duration,
    // `None` uses `throttle.timeout` of the config.
    timeout: Option<Duration>,
    retry: Option<Arc<RetryStrategy>>,
    pending: Option<Arc<OnPending>>,
    // A target with another type of metadata was added: `schedule()` fails.
    mixed: bool,
    shared: Arc<Shared>,
}

/// What the clones of a throttle share.
#[derive(Debug)]
struct Shared {
    permits: Semaphore,
    queued: AtomicUsize,
    active: AtomicUsize,
    wake_up_at: AtomicU64,
    // The next target of the round robin. `usize::MAX` until the first call picks one.
    next: AtomicUsize,
}

impl Shared {
    fn new(max_concurrent: usize) -> Arc<Self> {
        Arc::new(Self {
            permits: Semaphore::new(max_concurrent.clamp(1, Semaphore::MAX_PERMITS)),
            queued: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            wake_up_at: AtomicU64::new(0),
            next: AtomicUsize::new(usize::MAX),
        })
    }
}

/// Count something while it lasts: a call in the queue, or one that runs.
struct Count<'a>(&'a AtomicUsize);

impl<'a> Count<'a> {
    fn start(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for Count<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Throttle {
    /// Create a throttle. The key names its counters in the store: two throttles with the
    /// same key and store share them, even on different servers.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api").add_rule(Rule::per_second(10));
    /// ```
    pub fn build(key: impl Into<String>) -> Self {
        Self {
            key: Arc::from(key.into()),
            store: None,
            rules: Vec::new(),
            targets: Vec::new(),
            windows: Windows::default(),
            selection: Selection::default(),
            jitter: Duration::ZERO,
            timeout: None,
            retry: None,
            pending: None,
            mixed: false,
            shared: Shared::new(1),
        }
    }
}

impl<M: Send + Sync + 'static> Throttle<M> {
    /// The store of the cache that keeps the counters. Without it, the default store.
    ///
    /// Prefer a store only for throttles: the memory store drops the oldest values when
    /// it is full, and a store with `max_entry_size` drops values that are too big.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .store("throttle")
    ///     .add_rule(Rule::per_second(10));
    /// ```
    pub fn store(mut self, name: impl Into<String>) -> Self {
        self.store = Some(Arc::from(name.into()));
        self
    }

    /// Add a rule. A call only runs when every rule has room. The targets without rules
    /// of their own use the rules of the throttle.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_minute(600))
    ///     .add_rule(Rule::per_month(200_000));
    /// ```
    pub fn add_rule(mut self, rule: Rule) -> Self {
        self.rules.push(rule);
        self
    }

    /// Add many rules at once.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .set_rules([Rule::per_minute(600), Rule::per_month(200_000)]);
    /// ```
    pub fn set_rules(mut self, rules: impl IntoIterator<Item = Rule>) -> Self {
        self.rules.extend(rules);
        self
    }

    /// Add a target. Each target has counters of its own, and each call goes to one that
    /// has room. All the targets of a throttle have the same type of metadata.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_day(10_000))
    ///     .add_target(Target::new("first").with_metadata("first-key"))
    ///     .add_target(Target::new("second").with_metadata("second-key"));
    /// ```
    pub fn add_target<N: Send + Sync + 'static>(self, target: Target<N>) -> Throttle<N> {
        self.set_targets([target])
    }

    /// Add many targets at once, as the API keys of a configuration.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let keys = ["first-key", "second-key"];
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_day(10_000))
    ///     .set_targets(keys.map(|key| Target::new(key).with_metadata(key)));
    /// ```
    pub fn set_targets<N: Send + Sync + 'static>(
        self,
        targets: impl IntoIterator<Item = Target<N>>,
    ) -> Throttle<N> {
        let mut throttle = self.with_metadata::<N>();

        throttle.targets.extend(targets);
        throttle
    }

    /// How to pick the target of each call. The default is
    /// [`Selection::FirstAvailable`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_day(10_000))
    ///     .add_target(Target::new("first"))
    ///     .add_target(Target::new("second"))
    ///     .target_selection_strategy(Selection::RoundRobin);
    /// ```
    pub fn target_selection_strategy(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }

    /// Decide what happens when the function of a call fails. Without a strategy, the
    /// call returns the error at once.
    ///
    /// Every attempt counts in the rules, so always decide when to stop.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_second(10))
    ///     .add_target(Target::new("first"))
    ///     .add_target(Target::new("second"))
    ///     .retry_strategy(|retry| {
    ///         if retry.attempt >= retry.targets.len() {
    ///             return Decision::fail();
    ///         }
    ///
    ///         if retry.error.status == 429 {
    ///             return Decision::retry_other().cooldown(1.minutes());
    ///         }
    ///
    ///         Decision::retry_other()
    ///     });
    /// ```
    pub fn retry_strategy(
        mut self,
        strategy: impl Fn(&RetryContext<'_>) -> Decision + Send + Sync + 'static,
    ) -> Self {
        self.retry = Some(Arc::new(strategy));
        self
    }

    /// Run a function each time a call waits, as to write a log.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_second(10))
    ///     .on_pending(|pending| {
    ///         if pending.reason == Reason::RateLimit {
    ///             println!("{} waits {:?}", pending.key, pending.delay);
    ///         }
    ///     });
    /// ```
    pub fn on_pending(
        mut self,
        function: impl Fn(&PendingContext) + Send + Sync + 'static,
    ) -> Self {
        self.pending = Some(Arc::new(function));
        self
    }

    /// How many calls of this throttle run at the same time. The default is 1. Call it
    /// while building: the clones made before keep the old limit.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_second(10))
    ///     .max_concurrent(5);
    /// ```
    pub fn max_concurrent(mut self, amount: usize) -> Self {
        self.shared = Shared::new(amount);
        self
    }

    /// Add a random time, up to this one, to each wait. When many servers wait for the
    /// same window, they do not all call at the same millisecond.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_second(10))
    ///     .jitter(250.milliseconds());
    /// ```
    pub fn jitter(mut self, time: Duration) -> Self {
        self.jitter = time;
        self
    }

    /// The most a call waits before its function runs: for its turn, for the rules and for
    /// the lock of the counters. When the rules need longer, the call fails at once with
    /// [`ThrottleError::Timeout`], and nothing is counted. Each retry waits again at most
    /// this time. Without it, `throttle.timeout` of the config, 5 minutes by default.
    /// `Duration::MAX` waits as long as the rules need.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_minute(600))
    ///     .timeout(30.seconds());
    /// ```
    pub fn timeout(mut self, time: Duration) -> Self {
        self.timeout = Some(time);
        self
    }

    /// Change the size of a window, as in a test that cannot wait a whole minute.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// // The rule per minute resets every 100 milliseconds.
    /// let throttle = Throttle::build("example_api")
    ///     .add_rule(Rule::per_minute(1))
    ///     .window(Window::Minute, 100.milliseconds());
    /// ```
    pub fn window(mut self, window: Window, size: Duration) -> Self {
        self.windows.set(window, size);
        self
    }

    /// Run the function when the rules allow, and return what it returns. The function
    /// receives the target it must use: without targets, one with an empty id that uses
    /// the key of the throttle.
    ///
    /// Drop the future to cancel the call, as with `Timeout`: one that waits leaves the
    /// queue, and one that runs stops at its next `.await`.
    ///
    /// # Errors
    ///
    /// The error of the function, after the retry strategy decides to stop.
    /// [`ThrottleError::Timeout`] when the call would wait longer than its timeout,
    /// [`ThrottleError::MissingRule`] when a target has no rule, and the errors of the store
    /// at once, as they came.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let key = Throttle::build("docs:schedule")
    ///     .add_rule(Rule::per_second(10))
    ///     .add_target(Target::new("first").with_metadata("first-key"))
    ///     .schedule(async |target| Ok(target.metadata().to_string()))
    ///     .await?;
    ///
    /// assert_eq!(key, "first-key");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn schedule<T, Work, Fut>(&self, work: Work) -> Result<T, Exception>
    where
        Work: Fn(Target<M>) -> Fut + Send + Sync,
        Fut: Future<Output = Result<T, Exception>> + Send,
    {
        let targets = self.bound().map_err(ThrottleError::into_exception)?;
        let ids: Vec<String> = self
            .targets
            .iter()
            .map(|target| target.id.to_string())
            .collect();
        let single = self.targets.is_empty();
        let timeout = self
            .timeout
            .unwrap_or_else(|| Config::get::<ThrottleConfig>().timeout);
        // A timeout too far to count has no deadline.
        let deadline = || Instant::now().checked_add(timeout);
        let mut until = deadline();

        // A call waits in the queue until its function starts: for its turn, and then for a
        // rule. A retry waits again.
        let mut queued = Some(Count::start(&self.shared.queued));
        let _permit = match self.shared.permits.try_acquire() {
            Ok(permit) => permit,
            Err(_) => {
                self.notify(Reason::Concurrency, Duration::ZERO, None, 1);

                let turn = self.shared.permits.acquire();
                let permit = match until {
                    Some(until) => tokio::time::timeout_at(until, turn)
                        .await
                        .map_err(|_| self.timed_out().into_exception())?,
                    None => turn.await,
                };

                permit.map_err(|_| {
                    ThrottleError::Interrupted {
                        key: self.key.to_string(),
                    }
                    .into_exception()
                })?
            }
        };

        let mut attempt: usize = 1;
        let mut pinned = None;
        let mut avoided = None;
        // The error of the last attempt, which a retry that cannot run in time returns.
        let mut failure: Option<Exception> = None;

        loop {
            let waiting = queued
                .take()
                .unwrap_or_else(|| Count::start(&self.shared.queued));
            let reserved = self
                .reserve(&targets, pinned, avoided, attempt, until)
                .await;

            drop(waiting);

            let index = match reserved {
                Ok(index) => index,
                Err(error @ ThrottleError::Timeout { .. }) => {
                    return Err(failure.unwrap_or_else(|| error.into_exception()));
                }
                Err(error) => return Err(error.into_exception()),
            };

            let Some(target) = targets.get(index) else {
                return Err(ThrottleError::Interrupted {
                    key: self.key.to_string(),
                }
                .into_exception());
            };
            let result = {
                let _active = Count::start(&self.shared.active);

                work(target.clone()).await
            };
            let error = match result {
                Ok(value) => return Ok(value),
                Err(error) => error,
            };
            let Some(strategy) = &self.retry else {
                return Err(error);
            };
            let key = target.get_key().unwrap_or(&self.key);
            let decision = strategy(&RetryContext {
                error: &error,
                key,
                attempt,
                target_id: &target.id,
                targets: &ids,
            });

            if let Some(cooldown) = decision.cooldown.filter(|cooldown| !cooldown.is_zero()) {
                self.rest(target, cooldown, attempt).await;
            }

            match decision.next {
                Next::Fail => return Err(error),
                Next::RetrySame => {
                    pinned = (!single).then_some(index);
                    avoided = None;
                }
                Next::RetryOther => {
                    pinned = None;
                    avoided = (!single).then_some(index);
                }
            }

            failure = Some(error);
            until = deadline();
            attempt = attempt.saturating_add(1);
        }
    }

    /// The target with the counters of this throttle, to read or change them outside of a
    /// call, as in a job that sends metrics. It does not add the target to the throttle.
    ///
    /// # Errors
    ///
    /// [`ThrottleError::MissingRule`] when neither the target nor the throttle has rules.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:get_target").add_rule(Rule::per_month(200_000));
    /// let target = throttle.get_target(Target::new("main"))?;
    ///
    /// println!("{}", target.get_remaining(Window::Month).await?);
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn get_target<N>(&self, target: Target<N>) -> Result<Target<N>, ThrottleError> {
        self.bind(&target)
    }

    /// How many calls of this throttle run now.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api").add_rule(Rule::per_second(1));
    ///
    /// assert_eq!(throttle.get_active_count(), 0);
    /// ```
    pub fn get_active_count(&self) -> usize {
        self.shared.active.load(Ordering::Relaxed)
    }

    /// How many calls of this throttle wait for their turn.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api").add_rule(Rule::per_second(1));
    ///
    /// assert_eq!(throttle.get_queued_count(), 0);
    /// ```
    pub fn get_queued_count(&self) -> usize {
        self.shared.queued.load(Ordering::Relaxed)
    }

    /// About how long until a waiting call tries again. Zero when none waits for a rule.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use athenna_throttle::prelude::*;
    ///
    /// let throttle = Throttle::build("example_api").add_rule(Rule::per_second(1));
    ///
    /// assert_eq!(throttle.get_available_in(), Duration::ZERO);
    /// ```
    pub fn get_available_in(&self) -> Duration {
        let wake_up_at = self.shared.wake_up_at.load(Ordering::Relaxed);

        Duration::from_millis(wake_up_at.saturating_sub(state::now()))
    }

    /// Delete the counters and the cooldowns of this throttle and of its targets. The rest
    /// of the store stays.
    ///
    /// # Errors
    ///
    /// The errors of the store.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::prelude::*;
    ///
    /// # tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
    /// let throttle = Throttle::build("docs:truncate").add_rule(Rule::per_second(1));
    ///
    /// throttle.truncate().await?;
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub async fn truncate(&self) -> Result<(), ThrottleError> {
        let store = Cache::store(self.store.as_deref().unwrap_or("default"))?;

        store.delete(&self.key).await?;

        for target in &self.targets {
            store.delete(&format!("{}:{}", self.key, target.id)).await?;
        }

        self.shared.wake_up_at.store(0, Ordering::Relaxed);
        Ok(())
    }

    /// The same throttle, with targets of another type of metadata.
    fn with_metadata<N: Send + Sync + 'static>(self) -> Throttle<N> {
        let mut mixed = self.mixed;
        let targets: Box<dyn Any> = Box::new(self.targets);
        let targets = match targets.downcast::<Vec<Target<N>>>() {
            Ok(targets) => *targets,
            Err(targets) => {
                // Only a throttle without targets may change the type of its metadata.
                mixed |= targets
                    .downcast_ref::<Vec<Target<M>>>()
                    .is_none_or(|targets| !targets.is_empty());
                Vec::new()
            }
        };

        Throttle {
            key: self.key,
            store: self.store,
            rules: self.rules,
            targets,
            windows: self.windows,
            selection: self.selection,
            jitter: self.jitter,
            timeout: self.timeout,
            retry: self.retry,
            pending: self.pending,
            mixed,
            shared: self.shared,
        }
    }

    /// The targets of a call, with their counters. Without targets, one with the key of the
    /// throttle.
    fn bound(&self) -> Result<Vec<Target<M>>, ThrottleError> {
        if self.mixed {
            return Err(ThrottleError::MixedMetadata {
                key: self.key.to_string(),
            });
        }

        if !self.targets.is_empty() {
            return self
                .targets
                .iter()
                .map(|target| self.bind(target))
                .collect();
        }

        // Without targets, the metadata is `()`.
        let metadata = (Arc::new(()) as Arc<dyn Any + Send + Sync>)
            .downcast::<M>()
            .map_err(|_| ThrottleError::MixedMetadata {
                key: self.key.to_string(),
            })?;
        let target = Target {
            id: Arc::from(""),
            metadata,
            rules: Vec::new(),
            counter: None,
        };

        Ok(vec![self.bind_as(&target, Arc::clone(&self.key))?])
    }

    fn bind<N>(&self, target: &Target<N>) -> Result<Target<N>, ThrottleError> {
        self.bind_as(target, Arc::from(format!("{}:{}", self.key, target.id)))
    }

    fn bind_as<N>(&self, target: &Target<N>, key: Arc<str>) -> Result<Target<N>, ThrottleError> {
        let rules = match target.rules.is_empty() {
            true => self.rules.clone(),
            false => target.rules.clone(),
        };

        if rules.is_empty() {
            return Err(ThrottleError::MissingRule {
                key: self.key.to_string(),
            });
        }

        Ok(Target {
            id: Arc::clone(&target.id),
            metadata: Arc::clone(&target.metadata),
            counter: Some(Counter {
                store: self.store.clone(),
                key,
                rules: Arc::from(rules.as_slice()),
                windows: self.windows,
            }),
            rules,
        })
    }

    /// Wait until a target has room, count the call in it and return its position.
    async fn reserve(
        &self,
        targets: &[Target<M>],
        pinned: Option<usize>,
        avoided: Option<usize>,
        attempt: usize,
        until: Option<Instant>,
    ) -> Result<usize, ThrottleError> {
        loop {
            let mut wait = u64::MAX;

            for index in self.order(targets.len(), pinned, avoided) {
                let Some(counter) = targets
                    .get(index)
                    .and_then(|target| target.counter.as_ref())
                else {
                    continue;
                };
                let rest = counter.reserve(until).await.map_err(|error| match error {
                    ThrottleError::Timeout { .. } => self.timed_out(),
                    error => error,
                })?;

                if rest == 0 {
                    if self.selection == Selection::RoundRobin {
                        self.shared
                            .next
                            .store((index + 1) % targets.len(), Ordering::Relaxed);
                    }

                    return Ok(index);
                }

                wait = wait.min(rest);
            }

            // Waiting for nothing helps nobody: fail now when the rules need longer.
            if let Some(until) = until
                && Duration::from_millis(wait) > until.saturating_duration_since(Instant::now())
            {
                return Err(self.timed_out());
            }

            let mut delay = Duration::from_millis(wait.min(LONGEST_WAIT)) + self.random_jitter();

            if let Some(until) = until {
                delay = delay.min(until.saturating_duration_since(Instant::now()));
            }

            self.shared.wake_up_at.store(
                state::now().saturating_add(milliseconds(delay)),
                Ordering::Relaxed,
            );
            self.notify(Reason::RateLimit, delay, None, attempt);
            tokio::time::sleep(delay).await;
        }
    }

    /// The positions of the targets, in the order to try them.
    fn order(&self, amount: usize, pinned: Option<usize>, avoided: Option<usize>) -> Vec<usize> {
        if let Some(index) = pinned {
            return vec![index];
        }

        let start = match self.selection {
            Selection::FirstAvailable => 0,
            Selection::RoundRobin => self.turn(amount),
        };
        let mut order: Vec<usize> = (0..amount).map(|step| (start + step) % amount).collect();

        // With one target, "another" is the same one.
        if amount > 1
            && let Some(avoided) = avoided
        {
            order.retain(|&index| index != avoided);
        }

        order
    }

    /// Take the next turn of the round robin, so two calls at once start at different
    /// targets. The first call of a throttle starts at a random target.
    fn turn(&self, amount: usize) -> usize {
        let mut next = self.shared.next.load(Ordering::Relaxed);

        loop {
            let turn = match next < amount {
                true => next,
                false => {
                    let last = i64::try_from(amount.saturating_sub(1)).unwrap_or(i64::MAX);

                    usize::try_from(Number::random_int(0, last)).unwrap_or(0)
                }
            };
            let following = (turn + 1) % amount.max(1);

            match self.shared.next.compare_exchange(
                next,
                following,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return turn,
                Err(changed) => next = changed,
            }
        }
    }

    fn timed_out(&self) -> ThrottleError {
        ThrottleError::Timeout {
            key: self.key.to_string(),
        }
    }

    /// Rest a target after a failure. A store that fails only loses the rest.
    async fn rest(&self, target: &Target<M>, time: Duration, attempt: usize) {
        if let Some(counter) = &target.counter
            && let Err(error) = counter.cooldown(time).await
        {
            tracing::warn!(key = %counter.key, %error, "Cooldown of the throttle not saved");
        }

        self.notify(Reason::Cooldown, time, Some(&target.id), attempt);
    }

    fn random_jitter(&self) -> Duration {
        let jitter = i64::try_from(milliseconds(self.jitter)).unwrap_or(i64::MAX);

        if jitter == 0 {
            return Duration::ZERO;
        }

        Duration::from_millis(Number::random_int(0, jitter).unsigned_abs())
    }

    fn notify(&self, reason: Reason, delay: Duration, target_id: Option<&str>, attempt: usize) {
        let Some(pending) = &self.pending else {
            return;
        };

        pending(&PendingContext {
            reason,
            delay,
            key: self.key.to_string(),
            target_id: target_id.map(str::to_string),
            attempt,
            queued: self.get_queued_count(),
            active: self.get_active_count(),
            next_wake_up_at: state::instant(state::now().saturating_add(milliseconds(delay))),
        });
    }
}

impl<M> Clone for Throttle<M> {
    fn clone(&self) -> Self {
        Self {
            key: Arc::clone(&self.key),
            store: self.store.clone(),
            rules: self.rules.clone(),
            targets: self.targets.clone(),
            windows: self.windows,
            selection: self.selection,
            jitter: self.jitter,
            timeout: self.timeout,
            retry: self.retry.clone(),
            pending: self.pending.clone(),
            mixed: self.mixed,
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<M> fmt::Debug for Throttle<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Throttle")
            .field("key", &self.key)
            .field("store", &self.store)
            .field("rules", &self.rules)
            .field("targets", &self.targets)
            .field("selection", &self.selection)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}
