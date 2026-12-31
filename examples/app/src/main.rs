//! The program of the application: `app serve`, `app route:list`, `app hello`.

use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await
}
