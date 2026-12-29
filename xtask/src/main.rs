//! Development tasks of this repository. Run `cargo xtask` to list them.

mod docs;
mod guide;
mod inventory;

use std::env;
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const HELP: &str = "\
Usage: cargo xtask <task>

  check      Run everything below, plus format, lints and tests. CI runs this.
  crates     Compile each crate alone, the way a project installs it.
  docs       Check that every public function has an example of its own.
  guide      Check that the menu of the guide, its pages and their links agree.
  inventory  Check that no package was finished with something missing.
  redis      Start the Redis of the tests of cache in the port 6382, with Docker.
";

fn main() -> ExitCode {
    let task = env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "check" => check(),
        "crates" => crates(),
        "docs" => report("docs", docs::check(&root().join("crates"))),
        "guide" => report("guide", guide::check(&root())),
        "inventory" => report("inventory", inventory::check(&root().join("inventory"))),
        "redis" => redis(),
        _ => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\n{error}");
            ExitCode::FAILURE
        }
    }
}

fn check() -> Result {
    cargo("fmt --all --check")?;
    cargo("clippy --workspace --all-targets --all-features --quiet -- -D warnings")?;
    crates()?;
    redis()?;
    // nextest does not run the examples of the docs, so they need a step of their own.
    cargo("nextest run --workspace --all-features").map_err(|error| {
        format!("{error}\nIf nextest is not installed, run: cargo install cargo-nextest --locked")
    })?;
    // `#[service]` on an `impl` writes other code without the feature `testing`, which is
    // what a normal build of a project gets.
    cargo("nextest run -p athenna-ioc")?;
    cargo("test --doc --workspace --all-features --quiet")?;
    // Refuses a link of the docs that goes nowhere, because of `workspace.lints.rustdoc`.
    cargo("doc --workspace --all-features --no-deps --quiet")?;
    report("docs", docs::check(&root().join("crates")))?;
    report("guide", guide::check(&root()))?;
    report("inventory", inventory::check(&root().join("inventory")))
}

/// Compiling the whole workspace hides a missing feature or dependency in one
/// crate, because another crate may turn it on. Alone, there is nowhere to hide.
fn crates() -> Result {
    for path in folders(&root().join("crates"))? {
        let manifest = path.join("Cargo.toml");

        for features in ["--no-default-features", "--all-features"] {
            cargo(&format!(
                "check --quiet {features} --manifest-path {}",
                manifest.display()
            ))?;
        }
    }

    Ok(())
}

/// The port of the Redis of the tests of `cache`. Not 6379, so the tests never touch the
/// Redis of another project.
const REDIS_PORT: u16 = 6382;

/// The container that `redis()` starts.
const REDIS_CONTAINER: &str = "athenna-rust-tests-redis";

/// The tests of the store `redis` need a Redis in the port 6382. When none answers there,
/// Docker starts one.
fn redis() -> Result {
    let address = SocketAddr::from(([127, 0, 0, 1], REDIS_PORT));
    // Docker accepts the port before Redis is up, so only a `PONG` counts.
    let answers = || {
        let mut answer = [0; 5];

        TcpStream::connect_timeout(&address, Duration::from_millis(500))
            .and_then(|mut stream| {
                stream.set_read_timeout(Some(Duration::from_millis(500)))?;
                stream.write_all(b"PING\r\n")?;
                stream.read_exact(&mut answer)
            })
            .is_ok_and(|()| &answer == b"+PONG")
    };

    if answers() {
        return Ok(());
    }

    println!("> docker: redis:7-alpine in the port {REDIS_PORT}");

    let quiet = |arguments: &[&str]| {
        Command::new("docker")
            .args(arguments)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let port = format!("127.0.0.1:{REDIS_PORT}:6379");

    // A container of an earlier run that stopped is started again.
    if !quiet(&["start", REDIS_CONTAINER])
        && !quiet(&[
            "run",
            "--detach",
            "--name",
            REDIS_CONTAINER,
            "--publish",
            &port,
            "redis:7-alpine",
        ])
    {
        return Err(format!(
            "The tests of cache need a Redis in 127.0.0.1:{REDIS_PORT}: start one, or install Docker."
        )
        .into());
    }

    let started = Instant::now();

    while !answers() {
        if started.elapsed() > Duration::from_secs(30) {
            return Err(
                format!("The Redis of Docker did not answer in the port {REDIS_PORT}.").into(),
            );
        }

        thread::sleep(Duration::from_millis(200));
    }

    Ok(())
}

fn cargo(arguments: &str) -> Result {
    println!("> cargo {arguments}");

    let status = Command::new("cargo")
        .args(arguments.split(' '))
        .current_dir(root())
        .status()?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("Failed: cargo {arguments}").into())
    }
}

fn report(name: &str, problems: Result<Vec<String>>) -> Result {
    println!("> {name}");

    let problems = problems?;

    if problems.is_empty() {
        return Ok(());
    }

    Err(format!(
        "{}\n\n{} problem(s) in {name}.",
        problems.join("\n"),
        problems.len()
    )
    .into())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn folders(path: &Path) -> Result<Vec<PathBuf>> {
    let mut folders: Vec<_> = fs::read_dir(path)?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<_>>()?;

    folders.retain(|path| path.is_dir());
    folders.sort();

    Ok(folders)
}
