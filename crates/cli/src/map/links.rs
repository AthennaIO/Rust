//! What the map knows about one function, and what it does not.

use std::collections::{BTreeMap, BTreeSet};

/// What one function, or one closure, does.
#[derive(Debug, Default, Clone)]
pub(super) struct Links {
    /// In the order of the code, without repeating.
    pub(super) calls: Vec<usize>,
    /// Each table, and whether it changes.
    pub(super) tables: BTreeMap<String, bool>,
    /// The hosts of the other services.
    pub(super) hosts: BTreeSet<String>,
    /// The commands that it runs.
    pub(super) commands: BTreeSet<String>,
    pub(super) unsure: BTreeSet<Unsure>,
}

/// What the code does not say: a call that may be of the project, with the functions that it
/// may be, or a name that only exists when it runs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Unsure {
    pub(super) line: usize,
    pub(super) what: String,
    pub(super) maybe: Vec<usize>,
    /// The name is one that every library has, so it is probably of none of them.
    pub(super) is_common: bool,
}

impl Links {
    /// Add what another one does, without its doubts.
    pub(super) fn add(&mut self, other: &Self) {
        for call in &other.calls {
            if !self.calls.contains(call) {
                self.calls.push(*call);
            }
        }

        for (table, changes) in &other.tables {
            *self.tables.entry(table.clone()).or_default() |= changes;
        }

        self.hosts.extend(other.hosts.iter().cloned());
        self.commands.extend(other.commands.iter().cloned());
    }
}

impl Unsure {
    /// Something that no function of the project explains.
    pub(super) fn new(line: usize, what: &str) -> Self {
        Self {
            line,
            what: what.to_string(),
            maybe: Vec::new(),
            is_common: false,
        }
    }
}
