# artisan

> Run the commands of an application.

- Crate: `athenna-artisan`
- Candidates in Rust: clap, inquire, indicatif
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md), [logger](logger.md), [crypt](crypt.md)

## Decisions

Approved on 2026-12-27.

- A command is a struct with `#[command("account:exempt")]` and `impl Command`, whose `async fn handle(&mut self) -> Result<()>` does the work. The `///` of the struct is its description.
- Its fields with `#[argument]` and `#[opt]` are its input, and their types say how they are read: `String` is required, `Option<String>` optional, `Vec<String>` many values, `bool` a flag, numbers and `#[derive(Enum)]` are checked. Other fields are its state, as `Inject<T>`, `#[value("app.name")]` or the default of their type.
- A short option has one letter, as `short = 'r'`.
- `self.logger` and `self.prompt` exist in every command, without a field: `#[command]` makes the struct reach a shared value that has them. A field of the project with the same name comes first.
- `#[command]` registers the command at compile time, with linkme, and writes only data and a constructor: the name, the description, the settings and each argument and option. The parser, the help, `list` and `Artisan::commands_info()` read that same data. A project never sees clap.
- Settings are words of `#[command]`: `load_app` runs the providers before `handle()` (off by default), `stay_alive` keeps the application running after `handle()` until Ctrl+C or SIGTERM, and `env = "test"` sets `APP_ENV` when nothing else did.
- `Ok` exits with 0, an error with 1, and Ctrl+C or Esc in a question with 130, without a message. A mistake in the arguments shows the error and the help of the command. The parser never repeats a value in a message, so a secret typed in the wrong place does not reach the terminal or a log.
- `-v` shows the version of the `Cargo.toml` of the project (changed on 2026-12-29: after the name of a command that has a `-v` of its own, as `route:list -v`, it is that command's; `--version` is always the version, and `--env`, `-h` and `--help` stay of every command), and `display_name("Acme")` gives the name of the banner of the help.
- `Artisan::call("account:exempt acme --revoke")` runs a command in the same process, and splits its text as a shell does, with quotes. `Artisan::call_in_child()` runs the program of the application in another process, without a shell, and gives its `stdout`, `stderr` and exit code; the child receives the variables that Athenna read, and `.input()` answers its questions. In a test without a binary of the application, it fails with `E_NO_BINARY` unless `.path()`.
- `Artisan::route("greet", async |command| ..)` writes a command as a function, with `.argument("<name>", ..)`, `.option("-l, --loud", ..)`, `.default()`, `.description()` and the settings `.load_app()`, `.stay_alive()` and `.env()`. Each call changes the route at once, so the chain needs no end. The function reads each value by its name and type, `let name: String = command.argument("name")?;`, and has `logger` and `prompt`. The routes are written before the arguments are read, in a function with `#[routes(console)]` of `core` (done on 2026-12-30), and a mistake in one stops the program with `E_INVALID_ROUTE`. A value that does not fit its type fails when the function reads it, after the settings ran. The function is `Fn(RouteCommand) -> Future`, so a value that it keeps goes in with a clone; an `async move` closure that keeps one does not compile. They live in a list of the program, not in linkme, because a function is a value.
- Tests run the program of the application in another process, with `TestCommand::run("..")`: the binary that Cargo built for `tests/` (`CARGO_BIN_EXE_<name>`), or the one of `TestCommand::set_artisan_path()`. `TestOutput` has the asserts of the exit code and of the logs, without colors, and `.stdout()`/`.stderr()` look at one stream. A test in the same process uses `CommandLogger::fake()`, which keeps what `self.logger` writes, in `stdout()` and `stderr()`, and has asserts.
- An error of a command goes to `ConsoleExceptionHandler`: the code `E_SIMPLE_CLI` shows only the message, `LOG_PRETTY` shows `prettify()`, and the rest shows `Name: message`. A project registers its own with `ConsoleKernel::register_exception_handler()`. Only the program uses it: `Artisan::call()` gives the error back.
- `self.prompt` asks with inquire, on a thread of its own: `input`, `secret`, `confirm`, `editor`, `list` and `checkbox`, with `.default()`, `.validate()`, `.filter()`, `.when()`, `.prefix()` and `.suffix()` before `.await`. `secret()` shows `*` and gives a `Secret<String>`. A choice of `list` or `checkbox` gives a value of any type, as an enum. In a terminal, inquire draws the questions on the standard error. Without a terminal, each question reads one line of the standard input; when it ends, the question takes its default, or fails with the question. Ctrl+C or Esc exits with 130. A test answers with `CommandPrompt::fake().answer(..)`.
- `key:generate` writes `Crypt::generate_key()` to the `APP_KEY` of the `.env` file of the environment, `Env::file()` (as `.env.test` with `--env test`), when it exists, and of `.env` otherwise, as Laravel. It refuses to replace a key without `--force`, prints a new one with `--show` without changing any file, and creates `.env` from `.env.example` when it does not exist. It exists in every build, so `./app key:generate --show` works on a server (approved on 2026-12-27). It replaces only the line of the key, adds one when the file has none, follows a link, and writes through a temporary file that keeps the permissions of the old one.
- The commands of development (`make:*`, `template:customize`, `configure`) exist only in a development build, so the program of production and a CLI built with Athenna do not carry them.
- A CLI built with Athenna is the program of the application: `acme list` shows only its commands.

## Security

- The parser never repeats a value in an error.
- A `Secret<String>` field never appears in the help or in an error. The guide says that an argument is visible in `ps`, so a secret comes from the environment.
- `secret()` hides what is typed and gives a `Secret<String>`, so a log shows `***`. An error of a question never shows the answer.
- `key:generate` writes the key only to the `.env` file: no message shows it, unless `--show`, which writes it straight to the terminal and never to a channel of the logger. A failed write never leaves the file cut, and the file keeps its permissions.
- The `Debug` of `Artisan::call_in_child()` and `TestCommand::run()` leaves the `.input()` out, as it may have a password.

## Performance and memory

- The command tools are not loaded when the application only serves HTTP.
- A question runs on a thread of its own, so it does not stop the runtime.
