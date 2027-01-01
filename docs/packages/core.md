# core

> Boot the application: load configs, start providers, run HTTP, workers, cron or commands, and shut down.

- Crate: `athenna-core`, with its macros in `athenna-core-macros`
- Candidates in Rust: tokio, lambda_http (through `http`)
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [artisan](artisan.md)
- Optional: [http](http.md), [cron](cron.md), [queue](queue.md)

## Decisions

Approved on 2026-12-30.

- `Ignite` is the start of every application, and has nothing to find on the disk.
- A project never sees tokio. Athenna brings it, already configured, and `#[athenna::main]` starts it, with a thread for each core:

  ```rust
  #[athenna::main]
  async fn main() -> Result<()> {
      Ignite::new().console().await
  }
  ```

- `.console()` keeps the name of Node.js (`ignite.console()`), and reads the arguments of the program itself.
- An application is one program. In production its commands run with `./app serve` and `./app route:list`.
- In development every command runs with `cargo artisan <command>` (decided on 2026-12-27). The template brings a small crate, `artisan/`, and an alias in `.cargo/config.toml`, as the `cargo xtask` of many Rust projects. That crate does not use the code of the application, so it always compiles: it builds the application and runs the command in a child process. It comes with `cli`; until then, `cargo run -- serve`.
  - When the build fails, only a `make:*` runs, with the last program that was built, and it says so. Any other command stops at the error of the build.
  - A project that was never built has no last program, so a `make:*` needs a build that works once.
- `serve` stays here, since it starts the server in production too. `build`, `lint`, `test` and `install` are done by Cargo.
- There is no REPL: Rust has no REPL of a compiled application.
- The routes live in functions with `#[routes]` (HTTP, `src/routes/http.rs`) and `#[routes(console)]` (the commands of `Artisan::route()`, `src/routes/console.rs`), registered at compile time with linkme, as `rc.http.route` and `rc.console.route` of Node.js. The boot calls each one once in the process, sorted by its path, so a route is never written twice. The console ones run before the arguments are read; the HTTP ones in every boot, so `route:list` and `Route::url()` find them in a command.
- Options come first, then the application: `.boot_logs()`, `.shutdown_logs()`, `.display_name()`, then `.console()`, `.http_server()` (with `.host()`, `.port()` and `.aws_lambda()`) or `.fire()`. `.await` runs it.
- HTTP, workers and the scheduler may run in the same process, as in Node.js: `Ignite::new().http_server().worker().cron().await` boots once, with the providers of each application, and stops them together. Node.js skipped the providers of the second application, as `fire()` ran once; here the boot adds the providers that are missing. `.worker()` and `.cron()` come with `queue` and `cron`.
- `.fire()` starts the application without running anything: `.env`, the configuration, the routes and the providers, every one when no application was chosen, as Node.js. `#[athenna::main]` shuts them down when `main` ends.
- The boot logs of Node.js stay: `Provider (X) successfully booted`, `Http server started on (host:port)` and `Provider (X) successfully shutdown`. They are on by default for a server, a worker and the scheduler, and off for a command, as the `bin/artisan.ts` of the template of Node.js turned them off. `::1` is shown as `localhost:port`, and any other host as `host:port` (Node.js wrote a host that is not an IP without its port).
- AWS Lambda runs the HTTP server, as `httpServer({ isAWSLambda: true })` (kept on 2026-12-30, after it was first dropped by mistake): `Ignite::new().http_server().aws_lambda()`, in a program of its own, `src/bin/lambda.rs`, built with `cargo lambda build --release`, through the feature `aws-lambda`. It runs alone in its process. The `lambda` driver of `logger` stays dropped (approved on 2026-12-24): CloudWatch reads the standard output.

## What `#[athenna::main]` does

- Before the runtime starts, while the program has a single thread:
  1. `APP_BASE_PATH`, from the environment of the process, becomes the current folder; without it, the folder where the program started is the one of the project (as `setApplicationRootPath`).
  2. The console routes, and then the command of the arguments and its `APP_ENV` (from `--env`, or the `env` setting when nothing else gave one), through the hidden `athenna_artisan::__private::wanted_env()`, which writes nothing.
  3. `Env::load()`, and the variables of `.env` given to the process, without replacing the ones that it has, so the SDK of AWS and other libraries see them. This is the one `unsafe` of ARCHITECTURE.
  4. `APP_NAME` and `APP_VERSION` from the `Cargo.toml` of the package when nothing set them, and `ATHENNA_VERSION` (`Athenna Framework v0.1.0`), as `setRcContentAndAppVars`.
- `#[athenna::main(env_path = "config/.env")]` reads that file instead of the one of `APP_ENV`, as `envPath` of Node.js and `loadEnvironmentFrom()` of Laravel (approved on 2026-12-31). It is read before the runtime, so the process receives the same variables that Athenna reads, and `Env::file()` gives it to `key:generate`. A file that does not exist stops the program with `E_ENV_FILE` (Node.js went on without it). The tests keep reading `.env.test`. It replaced `Ignite::env_path()`, which ran after the runtime started, when the process could no longer receive the variables.
- It names the library of the package, `use my_app as _;`, when the package has a `src/lib.rs` (or `[lib] path`) and the code is a program or a test of `tests/` (`CARGO_BIN_NAME`, `CARGO_TARGET_TMPDIR`, read when the macro runs). Rust leaves out a crate that a program never names, with its sections, services, providers, commands and routes; the spike of 2026-12-30 showed it on macOS in debug, release and test builds, and showed that the line brings them back. `#[athenna::test]` does the same. The crates of Athenna turned on by a feature are always linked, as a project that only runs the migrations of `database` needs: rustc keeps the `#[used]` statics of each crate that it links.
- The exit code: `Ok` exits with 0. An error that reaches the end of `main` is written with `Log::fatal()` to the channel `exception`, prettified when `LOG_PRETTY` is on, and exits with 1. A command that failed exits with its own code, and its error is written once, by `ConsoleExceptionHandler` (the hidden code `E_COMMAND_EXIT` tells `main` so).
- A panic is written once, as `fatal`, by a hook, with the thread, the file, line and column, the context of the request when it happened in one, and the backtrace when `RUST_BACKTRACE` asks for it (approved on 2026-12-31, as the one log of Laravel). The error of a panic in a request, `E_PANIC`, still reaches the handler of errors, which answers 500 without writing it again: the hook tells `http` through the hidden `athenna_logger::__private::set_panics_logged()`. Without `core`, `http` writes it, as before. A panic of a task, as a request, only ends that task; a panic of `main` exits with 1. Logs are flushed on every exit.

## What the boot calls

- `Config::load()` and `Ioc::check()`, which stop the application with every problem at once. Once in the process: `Config::load()` builds the sections again from the environment, which would forget the `Config::set()` of a provider or a test after the first boot.
- `rc.directories` into `Path`, by the names of `Path::dirs()`, as `api_resources`. A name that `Path` does not know fails with `E_RC_DIRECTORY` (Node.js ignored it, so a typo moved nothing).
- `rc.environments` with the names of the applications of the last boot, as `["http"]` (Node.js added them to the ones of the configuration).
- The functions of `#[routes]`.
- The providers of the applications, from `athenna_ioc::__private::PROVIDERS`: `register()` of every one, then `boot()` of every one, one at a time, the ones of Athenna first and then the ones of the project, each group by name, so the services of Athenna are ready for the `boot()` of the project. `shutdown()` runs in the reverse order. An error of `register()` or `boot()` stops the application, and the providers that this boot already booted shut down. An error of `shutdown()` does not stop the others: the first one is returned, and the next ones are written to the channel `exception`.
- A command: `.console()` boots without providers. The hooks of `artisan` are replaced by the ones of `core`: `load_app` runs the providers of `Application::Console`, and the count of nested commands stays, so a command with `load_app` that another one calls finds the application running. Without `core`, `artisan` keeps its own hooks.
- A command without `load_app`, as `key:generate`, never checks `APP_KEY`, so it runs when the key is missing or cannot be used.
- `serve` boots `Application::Http` with the options of the `Ignite` of the program, listens, and waits for a signal.

## Shutdown

- Ctrl+C and SIGTERM both shut down gracefully: the server stops accepting connections, waits for the requests in the middle up to `http.shutdown_timeout`, and then `shutdown()` of the providers runs. Node.js exited at once on Ctrl+C, cutting requests and jobs.
- A second Ctrl+C exits at once, with the code 130, after flushing the logs.
- `app.signals` of Node.js is replaced: custom work at the end goes in `shutdown()` of a provider.
- On AWS Lambda, Lambda stops the function, so `shutdown()` does not run.

## Tests

- `#[athenna::test(http)]` (also `console`, `cron`, `worker`) starts the application before the setup, without listening: the checks, the routes and the providers of the application, and shuts them down after the test, even when it fails, as `BaseHttpTest` of Node.js. It needs an `async fn`. `#[athenna::test]` alone starts nothing: a unit test.
- The tests keep the `.env.test` that `#[athenna::test]` read: the boot does not read `.env` again when it was read.
- `BaseConsoleTest` is `TestCommand` of `artisan`; `BaseCronTest` comes with `cron`.
- `examples/app` is an application of the repository, built by the workspace. Its tests run its program: the commands, `.env` in the process, `APP_BASE_PATH`, the exit codes, `serve` with SIGTERM and a request in the middle, a second Ctrl+C, a port in use, `#[athenna::test(http)]`, and its `src/bin/lambda.rs` against a fake Runtime API of Lambda.

## Security

- The variables given to the process never replace one that it already has, and a name or value with `=` or a NUL byte is skipped.
- On AWS Lambda, the address of the client is the one of API Gateway, or the last one of `X-Forwarded-For` behind a load balancer, which writes it; the other `X-Forwarded-*` headers follow `http.trusted_proxies`, as on the server.
- A panic is written to the logs, never to a client.

## Performance and memory

- On shutdown, stop receiving work, finish what is running and only then close the connections, with a maximum time.
- The providers run one at a time: a start takes a little longer than with Node.js, which ran them concurrently, but the order never changes between starts.
- On AWS Lambda the loop of the runtime of AWS runs on a thread of its own, with a small runtime, because its future cannot move between threads. Lambda sends one event at a time, and the terminators and the log of a request finish before the next event, as Lambda may freeze the function after the answer.

## To decide in the plan

- From `http` (2026-12-29): `cargo artisan serve --watch`, as `serve --watch` of Node.js (nodemon) and `laravel dev`. The watch lives in the small `artisan/` crate, which already builds the application and runs it in a child process, so its code goes with `cli`: it watches `src/`, `Cargo.toml` and `.env`, builds again and restarts the server, and the browser reloads once it is ready. Its settings are `rc.commands.serve.watch`, as `rc.commands.serve.nodemon` of Node.js. Rust has no practical hot swap of code in a running process, so only the application is built again. Views are already read from disk on each render, and Vite reloads the frontend by itself.
