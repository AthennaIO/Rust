//! What the fakes of every package share. Only with the feature `testing`.

use std::sync::{Mutex, PoisonError};

/// The functions that turn off the fakes of the other packages.
static RESTORE: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

/// Run this function in `Mock::restore_all()`. The same one is kept once.
#[doc(hidden)]
pub fn on_restore(restore: fn()) {
    let mut list = RESTORE.lock().unwrap_or_else(PoisonError::into_inner);

    if !list
        .iter()
        .any(|known| std::ptr::fn_addr_eq(*known, restore))
    {
        list.push(restore);
    }
}

pub(crate) fn restore() {
    let list = RESTORE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();

    for restore in list {
        restore();
    }
}

/// The pattern is anywhere in the URL, and `*` takes any text.
#[doc(hidden)]
pub fn url_matches(pattern: &str, url: &str) -> bool {
    let mut rest = url;

    // The first place of each part leaves the most text for the next ones.
    for part in pattern.split('*').filter(|part| !part.is_empty()) {
        match rest.find(part) {
            Some(start) => rest = &rest[start + part.len()..],
            None => return false,
        }
    }

    true
}
