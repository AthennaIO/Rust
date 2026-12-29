# core

> Boot the application: load configs, start providers, run HTTP, workers, cron or commands, and shut down.

- Crate: `athenna-core`
- Candidates in Rust: tokio
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [artisan](artisan.md)
- Optional: [http](http.md), [cron](cron.md), [queue](queue.md)

## Decisions

- `Ignite` is the start of every application, and has nothing to find on the disk.
- A project never sees tokio. Athenna brings it, already configured, and `#[athenna::main]` starts it:

  ```rust
  #[athenna::main]
  async fn main() -> Result<()> {
      Ignite::new().artisan().await
  }
  ```

- An application is one program. In production its commands run with `./app serve`.
- In development every command runs with `cargo artisan <command>` (decided on 2026-12-27). The template brings a small crate, `artisan/`, and an alias in `.cargo/config.toml`, as the `cargo xtask` of many Rust projects. That crate does not use the code of the application, so it always compiles: it builds the application and runs the command in a child process.
  - When the build fails, only a `make:*` runs, with the last program that was built, and it says so. Any other command stops at the error of the build.
  - A project that was never built has no last program, so a `make:*` needs a build that works once.
- `serve`, `build`, `lint`, `test` and `install` are done by Cargo.
- There is no REPL.

## What the boot calls

- `Env::load()`, then `Config::load()`, then `Ioc::check()`, which stop the application with every problem at once.
- The providers of the application, from the hidden `athenna_ioc::__private::providers(application)`: `register()` of all of them, then `boot()`, then `shutdown()` at the end.
- For a command, `artisan` first finds it and its settings in the arguments, because `APP_ENV` (from `--env` or `env = "test"`) must be known before `.env` is read. Then the boot loads the configuration and gives the folders of the project to `Path`, also when `load_app` is off. The providers run only with `load_app`, and `stay_alive` waits for Ctrl+C or SIGTERM before `shutdown()`. A command with `load_app` that another one calls with `Artisan::call(..).with_settings()` finds the application running, so it neither starts it again nor shuts it down.
- `#[athenna::main]` gives `artisan` the version of the `Cargo.toml` of the project, for `-v`.
- Before `Artisan::parse()`, the function of the routes of the console of the project. A route written later, by a provider, is never found.
- A command without `load_app`, as `key:generate`, never checks `APP_KEY`, so it runs when the key is missing or cannot be used.
- Rust leaves out of the binary a crate that nothing uses, with its sections, services and providers, and nothing tells it. The canonical `main.rs` (`Ignite::new().artisan().await`) uses nothing of the project's `src/lib.rs`, which a project has for its tests in `tests/`. `#[athenna::main]` must link that library by itself (for example with `use my_app as _;` when `src/lib.rs` exists), or the boot must fail loudly. Until then, the guide asks for that line. Checked on macOS and Linux, in debug and release, on 2026-12-24.

## Performance and memory

- On shutdown, stop receiving work, finish what is running and only then close the connections, with a maximum time.

## To decide in the plan

- Should HTTP, workers and cron be able to run in the same process? Rust makes it cheap.
