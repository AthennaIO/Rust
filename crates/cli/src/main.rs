//! The program `athenna`.

use std::process::ExitCode;

use athenna_artisan::prelude::*;
use athenna_cli as _;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    Artisan::parse(std::env::args())
        .version(env!("CARGO_PKG_VERSION"))
        .await
}
