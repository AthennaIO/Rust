//! `athenna agents`: what a coding agent needs to work in the project, in the files that
//! each tool already reads.
//!
//! - `AGENTS.md` has a block of Athenna between two marks. The rest belongs to the project.
//! - `.agents/skills` has the skills, and `.claude/skills` has a link to each one.
//! - `.claude/agents`, `.codex/agents` and `.opencode/agents` have the reader, a helper.
//! - `.agents/athenna.json` remembers what was written, to know what somebody changed.

mod files;
mod reader;
mod skills;
#[cfg(test)]
mod tests;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

use crate::lint::Project;
use files::{Change, Files};
pub(crate) use reader::Settings;
pub(crate) use skills::skill;

/// Write the rules and the skills of Athenna for coding agents. Run it again after an update.
///
/// It keeps what you changed by hand, and never touches the rest of `AGENTS.md`.
#[command("agents")]
pub struct AgentsCommand {
    /// Replace the files that were changed by hand too.
    #[opt]
    force: bool,
}

impl Command for AgentsCommand {
    async fn handle(&mut self) -> Result<()> {
        let project = Project::find(&std::env::current_dir()?)?;
        let mut files = Files::open(&project.root, self.force)?;

        files.write_rules(&skills::rules(&project.agents))?;
        files.write_readers(&reader::files(&project.agents))?;
        files.write_skills(skills::SKILLS)?;

        let changes = files.close()?;
        let mut kept = 0;

        for (path, change) in &changes {
            match change {
                Change::Written => self.logger.success(format!("{path} written")),
                Change::Deleted => self.logger.success(format!("{path} deleted")),
                Change::Kept => {
                    kept += 1;
                    self.logger
                        .warn(format!("{path} kept: it was changed by hand"));
                }
            }
        }

        if kept > 0 {
            self.logger
                .info("Replace them too with `athenna agents --force`.");
        }

        if changes.is_empty() {
            self.logger.success("Everything is up to date.");
        }

        if files::claude_ignores_rules(&project.root) {
            self.logger
                .warn("Claude Code reads only your `CLAUDE.md`: add the line `@AGENTS.md` to it.");
        }

        Ok(())
    }
}
