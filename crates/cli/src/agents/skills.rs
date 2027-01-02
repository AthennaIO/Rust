//! The rules and the skills, which live in the folder `skills` of this crate.

use super::helpers::{RULE, Settings};

/// The block of `AGENTS.md`, without the part about the reader.
pub(super) const RULES: &str = include_str!("../../skills/rules.md");

/// Puts a file of the folder `skills` in the program, with its path.
macro_rules! skill {
    ($path:literal) => {
        ($path, include_str!(concat!("../../skills/", $path)))
    };
}

/// The block of `AGENTS.md` for the project.
pub(super) fn rules(settings: &Settings) -> String {
    match settings.reader {
        true => RULES.replacen("### How to work", &format!("{RULE}\n### How to work"), 1),
        false => RULES.to_string(),
    }
}

/// Each file with its path. The files of one skill stay together.
pub(super) const SKILLS: &[(&str, &str)] = &[
    skill!("athenna-code-placement/SKILL.md"),
    skill!("athenna-human-in-the-loop/SKILL.md"),
    skill!("athenna-project-docs/SKILL.md"),
    skill!("athenna-record-access/SKILL.md"),
    skill!("athenna-responses/SKILL.md"),
    skill!("athenna-review/SKILL.md"),
    skill!("athenna-system-design/SKILL.md"),
    skill!("athenna-system-design/background-work.md"),
    skill!("athenna-system-design/cache.md"),
    skill!("athenna-system-design/database.md"),
    skill!("athenna-system-design/dates-and-monitoring.md"),
    skill!("athenna-system-design/files-and-memory.md"),
    skill!("athenna-system-design/frontend.md"),
    skill!("athenna-system-design/kinds-of-application.md"),
    skill!("athenna-system-design/migrations-and-deploys.md"),
    skill!("athenna-system-design/other-services.md"),
    skill!("athenna-system-design/payments-and-webhooks.md"),
    skill!("athenna-system-design/same-time.md"),
    skill!("athenna-system-design/scheduled-tasks.md"),
    skill!("athenna-testing/SKILL.md"),
    skill!("athenna-validation/SKILL.md"),
];

/// The text of one file, without the header that only the agents read.
pub(crate) fn skill(path: &str) -> &'static str {
    let found = SKILLS.iter().find(|(name, _)| *name == path);
    let text = found.map_or("", |(_, text)| text);

    match text
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
    {
        Some((_, text)) => text,
        None => text,
    }
}
