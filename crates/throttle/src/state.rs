//! The counters of one target, as the store keeps them, and the math of the windows.
//!
//! Each window is split in `SLOTS` slots. The calls of one slot share one entry, so a
//! bucket never has more than about `SLOTS` entries, whatever the limit. An entry counts
//! from the end of its slot, so it leaves the window a little late and never early: the
//! throttle may wait up to one slot more than needed, and never lets a call too many pass.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::rule::{Rule, Window, Windows};

/// How many slots a window has.
pub(crate) const SLOTS: u64 = 1_000;

/// The farthest that a reset or a cooldown may be. A larger one is a broken value, as a
/// date read as a number of seconds.
pub(crate) const FARTHEST: u64 = 365 * 86_400_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct State {
    /// Until when the target rests, in milliseconds since 1970. Zero when it does not.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) cooldown: u64,

    /// The calls of each window: the end of a slot, in milliseconds since 1970, and how
    /// many calls the slot had. The name of the window is the key, so a change in the order
    /// of the rules does not mix them.
    #[serde(default)]
    pub(crate) buckets: BTreeMap<Window, Vec<(u64, u64)>>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Now, in milliseconds since 1970. The servers that share a store use their own clocks.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(crate::rule::milliseconds)
        .unwrap_or(0)
}

/// A time in milliseconds since 1970 as a `SystemTime`.
pub(crate) fn instant(milliseconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(milliseconds)
}

/// The end of the slot of `now`, in a window of `size` milliseconds.
fn slot(now: u64, size: u64) -> u64 {
    let length = (size / SLOTS).max(1);

    now.div_ceil(length).saturating_mul(length)
}

impl State {
    pub(crate) fn is_empty(&self) -> bool {
        self.cooldown == 0 && self.buckets.is_empty()
    }

    /// Drop what left its window, a cooldown that ended, and broken values: an entry with
    /// no calls, or one too far in the future to be real.
    pub(crate) fn prune(&mut self, windows: Windows, now: u64) {
        if self.cooldown <= now || self.cooldown > now.saturating_add(FARTHEST) {
            self.cooldown = 0;
        }

        let farthest = now.saturating_add(FARTHEST);

        self.buckets.retain(|window, bucket| {
            let start = now.saturating_sub(windows.size(*window));

            bucket.retain(|&(end, calls)| calls > 0 && end > start && end <= farthest);
            !bucket.is_empty()
        });
    }

    /// How many calls the window of the rule has now. Prune first.
    pub(crate) fn used(&self, window: Window) -> u64 {
        self.buckets
            .get(&window)
            .map_or(0, |bucket| bucket.iter().map(|&(_, calls)| calls).sum())
    }

    /// The first entry of the window, or `None` without entries. The calls are added in
    /// order, so it is the oldest one. After `rebuild()`, it is the one that the API gave,
    /// so the window waits for the reset of the API.
    fn oldest(&self, window: Window) -> Option<u64> {
        self.buckets
            .get(&window)
            .and_then(|bucket| bucket.first())
            .map(|&(end, _)| end)
    }

    /// How many milliseconds to wait before the next call. Zero means now. Prune first.
    pub(crate) fn wait(&self, rules: &[Rule], windows: Windows, now: u64) -> u64 {
        let mut wait = self.cooldown.saturating_sub(now);

        for rule in rules {
            if self.used(rule.window) < rule.limit {
                continue;
            }

            let size = windows.size(rule.window);
            let rest = match self.oldest(rule.window) {
                Some(end) => end.saturating_add(size).saturating_sub(now).max(1),
                // A limit of zero: no call fits, so check again after a whole window.
                None => size,
            };

            wait = wait.max(rest);
        }

        wait
    }

    /// Count one call in every window of the rules.
    pub(crate) fn add(&mut self, rules: &[Rule], windows: Windows, now: u64) {
        for rule in rules {
            let end = slot(now, windows.size(rule.window));
            let bucket = self.buckets.entry(rule.window).or_default();

            match bucket.iter_mut().find(|(slot, _)| *slot == end) {
                Some((_, calls)) => *calls = calls.saturating_add(1),
                None => bucket.push((end, 1)),
            }
        }
    }

    /// When the window frees its oldest calls, in milliseconds since 1970. With no calls,
    /// it is free now. Prune first.
    pub(crate) fn reset_at(&self, window: Window, windows: Windows, now: u64) -> u64 {
        self.oldest(window)
            .map_or(now, |end| end.saturating_add(windows.size(window)))
    }

    /// Replace the calls of the window with `used` calls that all leave it at `reset_at`.
    pub(crate) fn rebuild(&mut self, window: Window, windows: Windows, used: u64, reset_at: u64) {
        if used == 0 {
            self.buckets.remove(&window);
            return;
        }

        let end = reset_at.saturating_sub(windows.size(window));

        self.buckets.insert(window, vec![(end, used)]);
    }

    /// How long the store keeps the counters: until the last of them ends. Never less than
    /// the largest window of the rules, so the next calls find them.
    pub(crate) fn ttl(&self, rules: &[Rule], windows: Windows, now: u64) -> Duration {
        let mut until = now
            .saturating_add(windows.longest(rules))
            .max(self.cooldown);

        for (window, bucket) in &self.buckets {
            let size = windows.size(*window);

            for &(end, _) in bucket {
                until = until.max(end.saturating_add(size));
            }
        }

        Duration::from_millis(until.saturating_sub(now).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn windows() -> Windows {
        Windows::default()
    }

    #[test]
    fn a_call_counts_from_the_end_of_its_slot() {
        // A minute has slots of 60 ms.
        assert_eq!(slot(NOW + 1, 60_000), NOW + 60);
        assert_eq!(slot(NOW, 60_000), NOW);
        // A window smaller than the slots has slots of 1 ms.
        assert_eq!(slot(NOW + 7, 500), NOW + 7);
    }

    #[test]
    fn the_calls_of_one_slot_share_one_entry() {
        let rules = [Rule::per_month(1_000_000)];
        let mut state = State::default();

        for offset in 0..10_000 {
            state.add(&rules, windows(), NOW + offset);
        }

        // A month has slots of 43.2 minutes, so 10 seconds of calls fit in one or two.
        assert!(state.buckets[&Window::Month].len() <= 2);
        assert_eq!(state.used(Window::Month), 10_000);
    }

    #[test]
    fn a_bucket_never_has_more_entries_than_slots() {
        let rules = [Rule::per_second(u64::MAX)];
        let mut state = State::default();

        for offset in 0..5_000 {
            state.add(&rules, windows(), NOW + offset);
            state.prune(windows(), NOW + offset);
        }

        assert!(state.buckets[&Window::Second].len() as u64 <= SLOTS);
    }

    #[test]
    fn a_full_window_waits_until_its_oldest_call_leaves() {
        let rules = [Rule::per_second(2)];
        let mut state = State::default();

        state.add(&rules, windows(), NOW);
        state.add(&rules, windows(), NOW + 100);

        assert_eq!(state.wait(&rules, windows(), NOW + 200), 800);

        state.prune(windows(), NOW + 1_000);

        assert_eq!(state.used(Window::Second), 1);
        assert_eq!(state.wait(&rules, windows(), NOW + 1_000), 0);
    }

    #[test]
    fn the_longest_wait_of_the_rules_wins() {
        let rules = [Rule::per_second(1), Rule::per_minute(1)];
        let mut state = State::default();

        state.add(&rules, windows(), NOW);

        assert_eq!(state.wait(&rules, windows(), NOW), 60_000);
    }

    #[test]
    fn a_cooldown_waits_until_it_ends() {
        let rules = [Rule::per_second(10)];
        let state = State {
            cooldown: NOW + 5_000,
            ..State::default()
        };

        assert_eq!(state.wait(&rules, windows(), NOW), 5_000);
    }

    #[test]
    fn a_limit_of_zero_waits_a_whole_window() {
        let rules = [Rule::per_minute(0)];

        assert_eq!(State::default().wait(&rules, windows(), NOW), 60_000);
    }

    #[test]
    fn broken_entries_are_dropped() {
        let mut state = State::default();

        state.buckets.insert(
            Window::Minute,
            vec![
                (NOW, 0),
                (NOW + FARTHEST + 1, 3),
                (NOW - 60_000, 2),
                (NOW, 4),
            ],
        );
        state.cooldown = NOW + FARTHEST + 1;
        state.prune(windows(), NOW);

        assert_eq!(state.buckets[&Window::Minute], vec![(NOW, 4)]);
        assert_eq!(state.cooldown, 0);
    }

    #[test]
    fn after_a_rebuild_the_window_waits_for_the_reset_given() {
        let rules = [Rule::per_second(2)];
        let mut state = State::default();

        // A reset after the end of the window, and a new call after it.
        state.rebuild(Window::Second, windows(), 1, NOW + 2_000);
        state.add(&rules, windows(), NOW);

        assert_eq!(state.reset_at(Window::Second, windows(), NOW), NOW + 2_000);
        assert_eq!(state.wait(&rules, windows(), NOW), 2_000);
    }

    #[test]
    fn a_rebuild_keeps_one_entry_that_resets_at_the_time_given() {
        let mut state = State::default();

        state.rebuild(Window::Month, windows(), 150, NOW + 86_400_000);

        assert_eq!(state.used(Window::Month), 150);
        assert_eq!(
            state.reset_at(Window::Month, windows(), NOW),
            NOW + 86_400_000
        );
        assert_eq!(state.buckets[&Window::Month].len(), 1);

        state.rebuild(Window::Month, windows(), 0, NOW);

        assert!(state.is_empty());
    }

    #[test]
    fn the_ttl_covers_the_longest_window_the_cooldown_and_every_entry() {
        let rules = [Rule::per_second(1)];
        let mut state = State::default();

        assert_eq!(state.ttl(&rules, windows(), NOW), Duration::from_secs(1));

        state.cooldown = NOW + 60_000;

        assert_eq!(state.ttl(&rules, windows(), NOW), Duration::from_secs(60));

        // A reset after the end of the window, as 31 days for a month.
        state.rebuild(Window::Month, windows(), 10, NOW + 31 * 86_400_000);

        assert_eq!(
            state.ttl(&rules, windows(), NOW),
            Duration::from_secs(31 * 86_400)
        );
    }

    #[test]
    fn the_state_is_small_json() {
        let mut state = State::default();

        state.add(&[Rule::per_minute(10)], windows(), NOW);

        assert_eq!(
            serde_json::to_string(&state).unwrap_or_default(),
            format!(r#"{{"buckets":{{"minute":[[{NOW},1]]}}}}"#)
        );
    }
}
