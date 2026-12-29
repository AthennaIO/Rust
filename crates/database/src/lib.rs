//! Models, queries, migrations and transactions.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). It has no
//! code yet: see `docs/packages/database.md` for what it will do.

/// Everything a project needs to use this crate, in one import.
pub mod prelude {}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
use athenna_artisan as _;
use athenna_common as _;
use athenna_config as _;
use athenna_ioc as _;
use athenna_logger as _;
