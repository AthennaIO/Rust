//! `stay_alive` keeps the program after the command, until SIGTERM. Its own binary,
//! because the signal goes to the whole process.

#![cfg(unix)]

use std::time::{Duration, Instant};

use athenna_artisan::__private::run;
use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

/// Keep running.
#[command("serve:fake", stay_alive)]
struct ServeFake;

impl Command for ServeFake {
    async fn handle(&mut self) -> Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn waits_for_sigterm_after_the_command() {
    let started = Instant::now();
    let pid = std::process::id().to_string();

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));

        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid])
            .status();
    });

    let arguments = vec!["app".to_string(), "serve:fake".to_string()];
    let code = run(
        arguments,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await;

    assert_eq!(code, 0);
    assert!(started.elapsed() >= Duration::from_millis(300));
}
