use std::time::{Duration, SystemTime};

use athenna_common::Exception;

/// How a throttle picks the target of each call.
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Selection {
    /// Try the targets in the order they were added, and move to the next only when one
    /// has no room. Good to use the cheapest API first.
    #[default]
    FirstAvailable,
    /// Spread the calls among the targets, one after the other. Each throttle starts at a
    /// random target, so many servers do not all start at the first.
    RoundRobin,
}

/// What a throttle does after the function of a call fails: what the retry strategy
/// returns.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_throttle::Decision;
///
/// let decision = Decision::retry_other().cooldown(1.minutes());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub(crate) next: Next,
    pub(crate) cooldown: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    Fail,
    RetrySame,
    RetryOther,
}

impl Decision {
    /// Stop, and return the error of the function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Decision;
    ///
    /// let decision = Decision::fail();
    /// ```
    pub const fn fail() -> Self {
        Self {
            next: Next::Fail,
            cooldown: None,
        }
    }

    /// Call again with the same target. Every new call counts in the rules.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Decision;
    ///
    /// let decision = Decision::retry_same();
    /// ```
    pub const fn retry_same() -> Self {
        Self {
            next: Next::RetrySame,
            cooldown: None,
        }
    }

    /// Call again with any other target. With one target or none, it is the same as
    /// [`retry_same()`](Self::retry_same).
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_throttle::Decision;
    ///
    /// let decision = Decision::retry_other();
    /// ```
    pub const fn retry_other() -> Self {
        Self {
            next: Next::RetryOther,
            cooldown: None,
        }
    }

    /// Rest the target that failed for some time, as after a `429 Too Many Requests`. The
    /// rest is kept in the store, so every server respects it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_throttle::Decision;
    ///
    /// let decision = Decision::fail().cooldown(30.seconds());
    /// ```
    pub const fn cooldown(mut self, time: Duration) -> Self {
        self.cooldown = Some(time);
        self
    }
}

/// Why a call waits, in [`PendingContext`].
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
///             // A rule has no room left.
///         }
///     });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// A rule has no room left, or the target rests.
    RateLimit,
    /// The retry strategy made a target rest.
    Cooldown,
    /// The calls of the throttle reached `max_concurrent()`.
    Concurrency,
}

/// What the retry strategy receives after the function of a call fails.
///
/// # Examples
///
/// ```
/// use athenna_throttle::prelude::*;
///
/// let throttle = Throttle::build("example_api")
///     .add_rule(Rule::per_second(10))
///     .retry_strategy(|retry| {
///         if retry.error.status == 404 || retry.attempt >= 3 {
///             return Decision::fail();
///         }
///
///         Decision::retry_same()
///     });
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct RetryContext<'a> {
    /// The error of the function. `retry.error.original::<YourError>()` gives back the
    /// error of your type.
    pub error: &'a Exception,
    /// The key of the counters of the target that failed.
    pub key: &'a str,
    /// The number of the attempt that failed, from 1.
    pub attempt: usize,
    /// The id of the target that failed. Empty without targets.
    pub target_id: &'a str,
    /// The ids of all the targets of the throttle. Empty without targets.
    pub targets: &'a [String],
}

/// What `on_pending()` receives each time a call waits.
///
/// # Examples
///
/// ```
/// use athenna_throttle::prelude::*;
///
/// let throttle = Throttle::build("example_api")
///     .add_rule(Rule::per_second(10))
///     .on_pending(|pending| {
///         println!("{} waits {:?}: {:?}", pending.key, pending.delay, pending.reason);
///     });
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PendingContext {
    /// Why the call waits.
    pub reason: Reason,
    /// How long it waits. Zero for [`Reason::Concurrency`], which waits for another call.
    pub delay: Duration,
    /// The key of the throttle.
    pub key: String,
    /// The id of the target, for [`Reason::Cooldown`].
    pub target_id: Option<String>,
    /// The number of the attempt of the call, from 1.
    pub attempt: usize,
    /// How many calls wait for their turn in this throttle.
    pub queued: usize,
    /// How many calls of this throttle run now.
    pub active: usize,
    /// When the call tries again.
    pub next_wake_up_at: SystemTime,
}
