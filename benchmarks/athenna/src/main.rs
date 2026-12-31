//! `bench serve`: the application that is measured.

use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
