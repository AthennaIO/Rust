use std::env;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

use super::baseline::{Baseline, FILE};
use super::finding::Finding;
use super::report;
use super::settings::Project;

/// Check that a person can read the code: sizes, comments, one language, and no slop.
#[command("lint")]
pub struct LintCommand {
    /// Show every problem, and not only the first ones of each rule.
    #[opt]
    all: bool,

    /// Write the problems in JSON.
    #[opt]
    json: bool,

    /// Show what is worth a look, which never fails: long functions that decide a lot.
    #[opt]
    hints: bool,

    /// Accept the problems that exist today. Later, it only lets their number go down.
    #[opt]
    baseline: bool,
}

impl Command for LintCommand {
    async fn handle(&mut self) -> Result<()> {
        let project = Project::find(&env::current_dir()?)?;
        let (hints, findings): (Vec<_>, Vec<_>) = super::run(&project)?
            .into_iter()
            .partition(|finding| finding.rule.is_hint());

        if self.hints {
            return self.show(&hints);
        }

        if self.baseline {
            Baseline::count(&findings).write(&project.root)?;
        }

        let baseline = Baseline::read(&project.root)?;
        let total = findings.len();
        let findings = baseline.new_ones(findings);

        self.show(&findings)?;

        if !findings.is_empty() {
            let message = format!("The lint found {} problem(s).", findings.len());

            return Err(Exception::new(message).code("E_SIMPLE_CLI"));
        }

        if !self.json {
            self.show_success(total, baseline.total(), hints.len());
        }

        Ok(())
    }
}

impl LintCommand {
    fn show(&self, findings: &[Finding]) -> Result<()> {
        if self.json {
            println!("{}", serde_json::to_string_pretty(findings)?);
        } else {
            print!("{}", report::text(findings, self.all));
        }

        Ok(())
    }

    fn show_success(&self, now: usize, accepted: usize, hints: usize) {
        self.logger.success("The lint found nothing new.");

        if hints > 0 {
            self.logger.info(format!(
                "{hints} long function(s) decide a lot, and may be fine: see them with `athenna lint --hints`."
            ));
        }

        if now < accepted {
            self.logger.info(format!(
                "{FILE} accepts {accepted} problems and there are {now}: run `athenna lint --baseline` to keep the gain."
            ));
        }
    }
}
