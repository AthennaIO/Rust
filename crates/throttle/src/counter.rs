//! The counters of one target in the store, changed under a lock of the cache.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::time::Instant;

use athenna_cache::{Cache, CacheError, Lock, Store};
use athenna_common::Number;

use crate::ThrottleError;
use crate::rule::{Rule, Window, Windows, milliseconds};
use crate::state::{self, FARTHEST, State};

/// How long a lock lives when its owner stops before releasing it. It covers the slowest
/// change: 3 seconds to connect to Redis and 5 seconds for each of its two commands.
pub(crate) const LOCK_TTL: Duration = Duration::from_secs(15);

/// How long to try the lock before failing. Longer than `LOCK_TTL`, so a lock that was
/// left behind expires first.
const LOCK_WAIT: Duration = Duration::from_secs(16);

/// Where the counters of a target live, and the rules that use them.
#[derive(Debug, Clone)]
pub(crate) struct Counter {
    pub(crate) store: Option<Arc<str>>,
    pub(crate) key: Arc<str>,
    pub(crate) rules: Arc<[Rule]>,
    pub(crate) windows: Windows,
}

impl Counter {
    fn store(&self) -> Result<Store, ThrottleError> {
        Ok(Cache::store(self.store.as_deref().unwrap_or("default"))?)
    }

    fn rule(&self, window: Window) -> Result<Rule, ThrottleError> {
        self.rules
            .iter()
            .find(|rule| rule.window == window)
            .copied()
            .ok_or_else(|| ThrottleError::WindowNotFound {
                key: self.key.to_string(),
                window,
            })
    }

    /// Count one call when every rule has room. Otherwise, how many milliseconds to wait.
    /// The lock is tried until the deadline, then it fails with `ThrottleError::Timeout`.
    pub(crate) async fn reserve(&self, deadline: Option<Instant>) -> Result<u64, ThrottleError> {
        let rules = Arc::clone(&self.rules);
        let windows = self.windows;

        self.change_until(deadline, move |state, now| {
            let wait = state.wait(&rules, windows, now);

            if wait > 0 {
                return (wait, false);
            }

            state.add(&rules, windows, now);
            (0, true)
        })
        .await
    }

    /// Rest the target for some time, on every server that shares the store.
    pub(crate) async fn cooldown(&self, time: Duration) -> Result<(), ThrottleError> {
        let time = milliseconds(time).min(FARTHEST);

        self.change(move |state, now| {
            state.cooldown = state.cooldown.max(now.saturating_add(time));
            ((), true)
        })
        .await
    }

    pub(crate) async fn remaining(&self, window: Window) -> Result<u64, ThrottleError> {
        let rule = self.rule(window)?;
        let state = self.read().await?;

        Ok(rule.limit.saturating_sub(state.used(window)))
    }

    pub(crate) async fn reset_at(&self, window: Window) -> Result<SystemTime, ThrottleError> {
        self.rule(window)?;

        let now = state::now();
        let state = self.read().await?;

        Ok(state::instant(state.reset_at(window, self.windows, now)))
    }

    /// Set how many calls are left in the window, and keep when it resets.
    pub(crate) async fn update_remaining(
        &self,
        window: Window,
        remaining: u64,
    ) -> Result<(), ThrottleError> {
        self.sync(window, remaining, None).await
    }

    /// Set when the window resets, and keep how many calls it has.
    pub(crate) async fn update_reset_at(
        &self,
        window: Window,
        reset_in: Duration,
    ) -> Result<(), ThrottleError> {
        self.rule(window)?;

        let reset_in = self.reset_in(reset_in)?;
        let windows = self.windows;

        self.change(move |state, now| {
            let used = state.used(window);

            if used == 0 {
                return ((), false);
            }

            state.rebuild(window, windows, used, now.saturating_add(reset_in));
            ((), true)
        })
        .await
    }

    /// Set how many calls are left in the window and, if given, when it resets, at once.
    pub(crate) async fn sync(
        &self,
        window: Window,
        remaining: u64,
        reset_in: Option<Duration>,
    ) -> Result<(), ThrottleError> {
        let rule = self.rule(window)?;
        let reset_in = reset_in.map(|time| self.reset_in(time)).transpose()?;
        let windows = self.windows;

        self.change(move |state, now| {
            let used = rule.limit.saturating_sub(remaining.min(rule.limit));
            let reset_at = match reset_in {
                Some(reset_in) => now.saturating_add(reset_in),
                None if state.used(window) > 0 => state.reset_at(window, windows, now),
                None => now.saturating_add(windows.size(window)),
            };

            state.rebuild(window, windows, used, reset_at);
            ((), true)
        })
        .await
    }

    fn reset_in(&self, time: Duration) -> Result<u64, ThrottleError> {
        let time = milliseconds(time);

        if time > FARTHEST {
            return Err(ThrottleError::ResetTooFar {
                key: self.key.to_string(),
            });
        }

        Ok(time)
    }

    /// The counters as they are now, without writing anything.
    async fn read(&self) -> Result<State, ThrottleError> {
        let mut state = read(&self.store()?, &self.key).await?;

        state.prune(self.windows, state::now());
        Ok(state)
    }

    /// Change the counters under the lock of the key. The work runs in a task of its own,
    /// so a call that is dropped in the middle still writes and releases the lock.
    /// `change` returns its value and whether the state must be written.
    async fn change<T, Change>(&self, change: Change) -> Result<T, ThrottleError>
    where
        T: Send + 'static,
        Change: FnOnce(&mut State, u64) -> (T, bool) + Send + 'static,
    {
        self.change_until(None, change).await
    }

    /// [`Counter::change()`] that stops trying the lock at the deadline.
    async fn change_until<T, Change>(
        &self,
        deadline: Option<Instant>,
        change: Change,
    ) -> Result<T, ThrottleError>
    where
        T: Send + 'static,
        Change: FnOnce(&mut State, u64) -> (T, bool) + Send + 'static,
    {
        let store = self.store()?;
        let counter = self.clone();
        let key = self.key.to_string();

        tokio::spawn(async move { counter.locked(&store, deadline, change).await })
            .await
            .map_err(|_| ThrottleError::Interrupted { key })?
    }

    async fn locked<T, Change>(
        &self,
        store: &Store,
        deadline: Option<Instant>,
        change: Change,
    ) -> Result<T, ThrottleError>
    where
        Change: FnOnce(&mut State, u64) -> (T, bool),
    {
        let lock = store.lock(&format!("throttle:{}", self.key), LOCK_TTL);

        acquire(&lock, &self.key, deadline).await?;

        let result = async {
            let mut state = read(store, &self.key).await?;
            let now = state::now();

            state.prune(self.windows, now);

            let (value, write) = change(&mut state, now);

            if write {
                self.write(store, &state, now).await?;
            }

            Ok(value)
        }
        .await;

        // The lock expires after `LOCK_TTL` anyway, and the counters are already written.
        if let Err(error) = lock.release().await {
            tracing::warn!(key = %self.key, %error, "Lock of the throttle not released");
        }

        result
    }

    async fn write(&self, store: &Store, state: &State, now: u64) -> Result<(), ThrottleError> {
        if state.is_empty() {
            return Ok(store.delete(&self.key).await?);
        }

        let ttl = state.ttl(&self.rules, self.windows, now);

        Ok(store.set(&self.key, state).ttl(ttl).await?)
    }
}

/// A value that is not the state of a throttle, as one written by hand, counts as no calls.
/// Only an object counts: `serde` would also read a list, as `[1800000000000]`, as a state
/// with a cooldown.
async fn read(store: &Store, key: &str) -> Result<State, ThrottleError> {
    match store.get::<serde_json::Value>(key).await {
        Ok(Some(value)) if value.is_object() => {
            Ok(serde_json::from_value(value).unwrap_or_default())
        }
        Ok(_) | Err(CacheError::Decode { .. }) => Ok(State::default()),
        Err(error) => Err(error.into()),
    }
}

/// Try the lock again and again, a little later each time, until `LOCK_WAIT`. A call with a
/// deadline gives up at it first, with `ThrottleError::Timeout`.
async fn acquire(lock: &Lock, key: &str, deadline: Option<Instant>) -> Result<(), ThrottleError> {
    let give_up = Instant::now() + LOCK_WAIT;
    let mut attempt: u64 = 0;

    loop {
        if lock.acquire().await? {
            return Ok(());
        }

        let now = Instant::now();

        if deadline.is_some_and(|deadline| now >= deadline) {
            return Err(ThrottleError::Timeout {
                key: key.to_string(),
            });
        }

        if now >= give_up {
            return Err(CacheError::LockTimeout {
                name: format!("throttle:{key}"),
            }
            .into());
        }

        // From 5 to 50 milliseconds, plus up to 5, so the waiting calls do not retry in step.
        let backoff = (5 + attempt * 2).min(50) + Number::random_int(0, 5).unsigned_abs();
        let wake_up = (now + Duration::from_millis(backoff))
            .min(give_up)
            .min(deadline.unwrap_or(give_up));

        tokio::time::sleep_until(wake_up).await;
        attempt += 1;
    }
}
