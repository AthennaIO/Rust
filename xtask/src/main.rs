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
  postgres   Start the PostgreSQL of the tests of database in the port 25432, and a PgBouncer
             in front of it in the port 26432, with Docker.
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
        "postgres" => postgres(),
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
    cargo("run --quiet -p athenna-cli -- lint")?;
    cargo("clippy --workspace --all-targets --all-features --quiet -- -D warnings")?;
    crates()?;
    redis()?;
    postgres()?;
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

/// The port of the PostgreSQL of the tests of `database`. Not 5432, so the tests never touch
/// the database of another project.
const POSTGRES_PORT: u16 = 25432;

/// The container that `postgres()` starts.
const POSTGRES_CONTAINER: &str = "athenna-rust-tests-postgres";

/// The port of the PgBouncer of the tests of `database`, in transaction mode.
const PGBOUNCER_PORT: u16 = 26432;

/// The container of the PgBouncer that `postgres()` starts.
const PGBOUNCER_CONTAINER: &str = "athenna-rust-tests-pgbouncer";

/// The network of Docker where the PgBouncer finds the PostgreSQL.
const NETWORK: &str = "athenna-rust-tests";

/// Run a command of Docker, without its output, and tell whether it worked.
fn docker(arguments: &[&str]) -> bool {
    Command::new("docker")
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Whether a PostgreSQL, or a PgBouncer, answers in the port: Docker accepts the port before
/// it is up, and PostgreSQL accepts it while it starts, so only a request of a password,
/// `R`, counts.
fn postgres_answers(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut startup = Vec::new();
    let options = b"user\0athenna\0database\0athenna\0\0";

    startup.extend_from_slice(&(8 + options.len() as u32).to_be_bytes());
    startup.extend_from_slice(&196_608_u32.to_be_bytes());
    startup.extend_from_slice(options);

    let mut answer = [0; 1];

    TcpStream::connect_timeout(&address, Duration::from_millis(500))
        .and_then(|mut stream| {
            stream.set_read_timeout(Some(Duration::from_millis(500)))?;
            stream.write_all(&startup)?;
            stream.read_exact(&mut answer)
        })
        .is_ok_and(|()| &answer == b"R")
}

/// Wait for the port to answer, for a minute at most.
fn wait_postgres(port: u16, name: &str) -> Result {
    let started = Instant::now();

    while !postgres_answers(port) {
        if started.elapsed() > Duration::from_secs(60) {
            return Err(format!("The {name} of Docker did not answer in the port {port}.").into());
        }

        thread::sleep(Duration::from_millis(200));
    }

    Ok(())
}

/// The tests of `database` need a PostgreSQL in the port 25432, with the user, the password
/// and the database `athenna`, and a PgBouncer in front of it, in the port 26432. When none
/// answers there, Docker starts them.
fn postgres() -> Result {
    if !postgres_answers(POSTGRES_PORT) {
        start_postgres()?;
    }

    // `unaccent()` of the query builder needs the extension. It is made once here, since
    // two tests that make it at the same time may both fail.
    if !docker(&[
        "exec",
        POSTGRES_CONTAINER,
        "psql",
        "-U",
        "athenna",
        "-d",
        "athenna",
        "-q",
        "-c",
        "CREATE EXTENSION IF NOT EXISTS unaccent",
    ]) {
        println!(
            "> the tests of `unaccent()` need `CREATE EXTENSION unaccent` in the database of the tests"
        );
    }

    if !postgres_answers(PGBOUNCER_PORT) {
        start_pgbouncer()?;
    }

    Ok(())
}

/// Start the PostgreSQL of the tests.
fn start_postgres() -> Result {
    println!("> docker: postgres:18-alpine in the port {POSTGRES_PORT}");

    let port = format!("127.0.0.1:{POSTGRES_PORT}:5432");

    docker(&["network", "create", NETWORK]);

    // A container of an earlier run that stopped is started again.
    if !docker(&["start", POSTGRES_CONTAINER])
        && !docker(&[
            "run",
            "--detach",
            "--name",
            POSTGRES_CONTAINER,
            "--network",
            NETWORK,
            "--publish",
            &port,
            "--env",
            "POSTGRES_USER=athenna",
            "--env",
            "POSTGRES_PASSWORD=athenna",
            "--env",
            "POSTGRES_DB=athenna",
            "postgres:18-alpine",
        ])
    {
        return Err(format!(
            "The tests of database need a PostgreSQL in 127.0.0.1:{POSTGRES_PORT}: start one, or install Docker."
        )
        .into());
    }

    wait_postgres(POSTGRES_PORT, "PostgreSQL")
}

/// Start the PgBouncer of the tests, in transaction mode with one connection to PostgreSQL,
/// so two clients always share it.
fn start_pgbouncer() -> Result {
    println!("> docker: edoburu/pgbouncer:v1.26.2-p0 in the port {PGBOUNCER_PORT}");

    let port = format!("127.0.0.1:{PGBOUNCER_PORT}:5432");

    // The PostgreSQL of an earlier version of this task is out of the network.
    docker(&["network", "create", NETWORK]);
    docker(&["network", "connect", NETWORK, POSTGRES_CONTAINER]);

    if !docker(&["start", PGBOUNCER_CONTAINER])
        && !docker(&[
            "run",
            "--detach",
            "--name",
            PGBOUNCER_CONTAINER,
            "--network",
            NETWORK,
            "--publish",
            &port,
            "--env",
            &format!("DB_HOST={POSTGRES_CONTAINER}"),
            "--env",
            "DB_USER=athenna",
            "--env",
            "DB_PASSWORD=athenna",
            "--env",
            "AUTH_TYPE=scram-sha-256",
            "--env",
            "POOL_MODE=transaction",
            "--env",
            "DEFAULT_POOL_SIZE=1",
            "--env",
            "MAX_PREPARED_STATEMENTS=0",
            "--env",
            "LISTEN_PORT=5432",
            "edoburu/pgbouncer:v1.26.2-p0",
        ])
    {
        return Err(format!(
            "The tests of database need a PgBouncer in 127.0.0.1:{PGBOUNCER_PORT}: start one, or install Docker."
        )
        .into());
    }

    wait_postgres(PGBOUNCER_PORT, "PgBouncer")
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
