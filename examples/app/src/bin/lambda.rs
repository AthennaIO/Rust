//! The application on AWS Lambda, built with `cargo lambda build --release`.

use athenna::prelude::*;

#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().http_server().aws_lambda().await
}
