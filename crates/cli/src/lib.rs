//! The `athenna` command: checks a project, creates new ones and runs the `make:*` generators.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). `athenna lint` finds
//! what makes the code hard to read for a person, and `athenna check` runs everything that
//! has to pass before the code is ready. See `docs/packages/cli.md` for what comes next.

mod check;
mod lint;

pub use check::CheckCommand;
pub use lint::LintCommand;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{CheckCommand, LintCommand};
}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
use athenna_config as _;
use athenna_view as _;
