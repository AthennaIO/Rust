//! What a project already had when it started to use the lint. The number of problems of each
//! file may only go down.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use athenna_common::prelude::*;

use super::finding::Finding;

/// The file, beside the `Cargo.toml` of the root. It goes to Git.
pub(super) const FILE: &str = "lint_baseline.json";

/// How many problems of each rule each file may have.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Baseline(BTreeMap<String, BTreeMap<String, usize>>);

impl Baseline {
    pub(super) fn read(root: &Path) -> Result<Self> {
        let path = root.join(FILE);

        if !path.exists() {
            return Ok(Self::default());
        }

        Ok(Self(serde_json::from_str(&fs::read_to_string(path)?)?))
    }

    pub(super) fn count(findings: &[Finding]) -> Self {
        let mut baseline = Self::default();

        for finding in findings {
            let file = baseline.0.entry(finding.file.clone()).or_default();

            *file.entry(finding.rule.name().to_string()).or_default() += 1;
        }

        baseline
    }

    /// Write the numbers of now. A file that already exists only lets them go down.
    pub(super) fn write(&self, root: &Path) -> Result<()> {
        let old = Self::read(root)?;
        let mut new = BTreeMap::new();

        for (file, rules) in &self.0 {
            let rules = rules.iter().map(|(rule, count)| {
                let count = if root.join(FILE).exists() {
                    *count.min(&old.allowed(file, rule))
                } else {
                    *count
                };

                (rule.clone(), count)
            });
            let rules: BTreeMap<_, _> = rules.filter(|(_, count)| *count > 0).collect();

            if !rules.is_empty() {
                new.insert(file.clone(), rules);
            }
        }

        fs::write(
            root.join(FILE),
            format!("{}\n", serde_json::to_string_pretty(&new)?),
        )?;

        Ok(())
    }

    /// Keep the findings of a rule in a file when there are more than it may have.
    pub(super) fn new_ones(&self, findings: Vec<Finding>) -> Vec<Finding> {
        let now = Self::count(&findings);

        findings
            .into_iter()
            .filter(|finding| {
                let (file, rule) = (&finding.file, finding.rule.name());

                now.allowed(file, rule) > self.allowed(file, rule)
            })
            .collect()
    }

    pub(super) fn total(&self) -> usize {
        self.0.values().flat_map(BTreeMap::values).sum()
    }

    fn allowed(&self, file: &str, rule: &str) -> usize {
        self.0
            .get(file)
            .and_then(|rules| rules.get(rule))
            .copied()
            .unwrap_or_default()
    }
}
