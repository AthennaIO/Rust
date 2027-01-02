//! The `athenna` command: the lint, the map, the guide and the reviews of a Rust project.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). `athenna lint` finds
//! what makes the code hard to read for a person, and `athenna check` runs everything that
//! has to pass before the code is ready. `athenna agents` writes the rules and the skills for
//! coding agents, `athenna guide` shows the guide of the version in use, and `athenna map`
//! shows where each thing is and what depends on it. `athenna ai:review` reviews a change with
//! the agent of the person, and `athenna ai:inspect` one route. See `docs/packages/cli.md` for
//! what comes next.

mod agents;
mod check;
mod guide;
mod lint;
mod map;
mod review;

pub use agents::AgentsCommand;
pub use check::CheckCommand;
pub use guide::GuideCommand;
pub use lint::LintCommand;
pub use map::MapCommand;
pub use review::{InspectCommand, ReviewCommand};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        AgentsCommand, CheckCommand, GuideCommand, InspectCommand, LintCommand, MapCommand,
        ReviewCommand,
    };
}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
use athenna_config as _;
use athenna_view as _;
