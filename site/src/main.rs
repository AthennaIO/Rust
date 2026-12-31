//! The website of Athenna: `site serve`, and `site docs:build` to write its pages.

use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
