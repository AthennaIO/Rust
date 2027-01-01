# Architecture

The decisions that are valid for every package. When a package needs an exception, write it here first.

## Goals

1. **Clean code in the application.** Rust is a complex language. The framework takes that complexity, so the project does not have to.
2. **Docs where the code is.** Someone reading only the editor hint, person or agent, knows what a function does and how to use it.
3. **Nothing lost by accident.** Everything the Node.js version has is ported, replaced or dropped on purpose.
4. **Better, not only translated.** Each package is a chance to fix security problems, remove what nobody uses and spend less memory.

## Clean code in the application

- Keep the names of the Node.js version, in `snake_case`: `findMany` is `find_many`.
- The keys of the JSON that Athenna writes and reads are in `snake_case` too, as `created_at` and `status_code`, and so are the names written as texts, as the rules of an error (`max_length`) and the default name of a middleware (decided on 2027-01-01). A format that is not ours keeps its own names: JSON Schema and OpenAPI, AWS Lambda, S3, the manifest of Vite and the functions of the Edge templates. A project changes the case of its own structs with `#[serde(rename_all = "camelCase")]`.
- One import is enough: `use athenna::prelude::*;`. See [Names](#names) for what may be in it.
- A project never has to write a lifetime (`'a`), `Arc`, `Box`, `Mutex` or a complicated generic to use a public API. If it does, the API is wrong.
- When Rust forces a different name or shape, the difference is approved before the code is written.
- When a macro is used the wrong way, the error says what to do in one simple sentence.

Four things cannot be hidden, because they are the language itself:

| You see | It means |
| --- | --- |
| `user.save().await` | Wait for it. Unlike a JavaScript promise, **nothing runs until you `.await`** |
| `user.save().await?` | If it fails, stop here and return the error. It replaces most `try/catch` |
| `Option<User>` | There may be no user. It replaces `null` and `undefined` |
| `&user` | Lend the value. Without `&`, you give it away and cannot use it again |

### Names

A prelude brings every name at once, so names must be chosen with care:

- **Never use a name that Rust already gives to every file**, such as `String`, `Option`, `Result`, `Vec` or `Box`. Ours would silently take its place, and `name: String` in a struct of the project would stop compiling. The Node.js version has two of them, which get new names: `String` is `Str`, and `Option` of `artisan` is `Opt`.
- The only exception is `Result`. It is the one of Rust with a default error, so `Result<User>` means `Result<User, Exception>`, and every other use still compiles.
- **A name exists in only one prelude.** Today `Context` exists in `http`, `queue`, `event`, `cron` and `mcp`, and `Route`, `Request`, `Router` and `Server` exist in both `http` and `mcp`. The compiler refuses the repeated ones in the `athenna` crate.
- `Path` and `File` are allowed, because a project that also needs the ones from Rust imports them by name.

The new names are decided in the before and after of each package.

## Packages

- One repository and one crate per package, called `athenna-<name>`. Every crate can be installed alone.
- The `athenna` crate has no code. It re-exports the others behind features, and enabling two packages also enables the integration between them.
- `cargo xtask crates` compiles each crate alone, because a full build hides a missing dependency.
- The application registers what it has at compile time. There is no import by path while the application runs.

### Dependencies

Cargo refuses crates that depend on each other. The Node.js version has four of these cycles:

| Cycle | How it is solved |
| --- | --- |
| `artisan` and `view` | Only the `make:*` commands needed `view`. Their code lives in `cli`, above both, and the development build of the application receives it, so they run inside the application (decided on 2026-12-27) |
| `http` and `otel` | `http` emits `tracing` spans and does not know `otel`. `otel` listens to them |
| `http` and `vite` | `vite` depends on `http`, never the opposite |
| `ioc` and `test` | `test` uses `ioc`, never the opposite. How mocks work is in [Mocks](#mocks) |

The same `tracing` rule is valid for `cron`, `queue` and `event`, which also import `otel` today.

A dependency that only some projects need is a feature, such as `view` in `http`.

## Macros

Macros replace the decorators: `#[model]`, `#[controller]`, `#[service]`, `#[worker]`, `#[scheduler]`, `#[command]`. `#[section]` and `#[config]` replace the files of `src/config`.

- Use a macro only when a function cannot do the job. Queries, migrations and facades are normal functions, because the editor completes them better.
- Rust requires macros to live in a crate of their own. A package that needs them gets `athenna-<name>-macros`, which nobody installs directly: the package re-exports it.
- The generated code finds the runtime crate with `proc-macro-crate`. This was tested with the package installed alone, through `athenna` and with another name.
- A crate that uses its own macros, in its tests or examples, needs `extern crate self as athenna_<name>;` in its `lib.rs`. Without it, the generated path does not compile there.
- Everything a macro generates has docs too, so `User::query()` shows them in the editor.

## From Node.js to Rust

| Node.js | Rust |
| --- | --- |
| Exceptions | `Result` and an enum of errors. See [Errors](#errors) |
| `null`, `undefined` | `Option` |
| Decorators and `Reflect` | Macros, resolved at compile time |
| `import()` by path | Registered at compile time, with linkme. Only the crates that the application uses are in the lists: Rust leaves out a crate that nothing uses, and `use my_crate as _;` brings it back |
| `Config.get('app.name')` returning `any` | `Config::get::<App>().name`, from a struct with `#[section]`. A test changes one value with `Config::set("app.name", ...)`, which checks the key and the type |
| A function inside a config, as `isToLogRequest` | A method of the package, called in the code of the boot. A config has only data |
| `.athennarc.json` | The attribute of each service, command or provider. The section `rc` keeps `directories`, `templates` and `environments` |
| Extending `BaseModel` or `BaseCommand` | A trait, usually implemented by a macro |
| `Macroable` | A trait in the project that adds methods to our types |
| Two signatures for one method | Two names, or one argument that takes every form: each form of `where` is a condition of `filter`, as `filter(User::age.ge(18))` |
| Options object of a call, as `load({ withSub: false })` | Methods after the call, ended by `.await`: `Folder::new("src").load().without_sub().await?`, as `Exec::command("ls").cwd("src").await?`. Each call accepts only its own options. A sync call ends with `.sync()`: `Folder::new("src").load().without_sub().sync()?`. What the whole object uses stays on it, before the call: `Log::config().level(Level::Trace)`, `HttpClient::builder().timeout(..)`. Decided on 2026-12-25: a struct with `..Default::default()` was hard to read, and options on the object mixed the options of every call. A struct stays only for data, as the filters that a request sends |
| `Promise.all` | `try_join!`, or a set of tasks when the amount is unknown |
| `AsyncLocalStorage` | A task-local value |
| Union of strings, `{ kind: 'hold', ... }` | An enum. A new case does not compile until every `match` handles it |
| `number` | `i32`, `i64`, `f64` or a decimal. Money is never `f64` |
| `string.length` | Counts bytes, not characters. Text limits must count characters |

## Errors

Rust already has a good answer for errors: `Result`, `?` and an enum with what can go wrong. Athenna uses it, and adds only the information that Rust does not have.

- Each package has an enum of errors, written with `thiserror`. An application does the same.
- `Exception` is a struct with a status, a code, a message, a help text, details and other information, as in the Node.js version. It is what a controller, a worker or a command returns.
- An error becomes an `Exception` with `?`, including the ones from other libraries. One inside a `Box<dyn Error>` needs `Exception::from_box`. The original is kept inside with its own type, so its values can still be read.
- `#[derive(Exception)]` gives a status, a code and a help text to each case of an enum. The fields marked with `#[exception(other_infos)]` go along.
- `Exception` is not a `std::error::Error`: Rust does not allow that together with `?` converting every other error. `into_error()` gives one to the libraries that need it.
- `exception.location` is the line where the error became an `Exception`, usually the one with `?`. It takes the place of the stack.
- `#[derive(Error)]` writes `::thiserror`, so a project needs `thiserror` in its `Cargo.toml` too.
- An error that nobody gave a status is a 500, and its message only goes to the log.

```rust
#[derive(Debug, Error, Exception)]
pub enum BookingError {
    #[error("this time is already taken")]
    #[exception(status = 409, help = "Choose another time.")]
    TimeTaken,

    #[error("the request to the calendar failed")]
    #[exception(status = 503)]
    Calendar(#[from] reqwest::Error),
}
```

## Enums

Enums are the ones of Rust, with methods in an `impl`. `#[derive(Enum)]` adds only what Rust does not have: the list of values, and the conversion from and to text that the database and JSON need.

## Helpers

Every helper of the Node.js version exists here, because they make a project easier to write and to read. Only what has no meaning in Rust is left out, such as importing a file by its path while the application runs.

- They are called with `::`, and the names are in `snake_case`: `Is.Uuid(id)` is `Is::uuid(id)`. `sleep()` is the only one alone, without a type in front.
- Rust has no optional arguments. An option that is used becomes a second function, such as `Str::random_with_crc`. An option that nobody used is left out.
- A helper never needs more than one import.

## JSON

- The JSON of Rust is `serde_json::Value`. The helpers that work with any JSON, such as `Json`, `Clean` and `Filters`, receive it.
- `serde_json` keeps the keys in the order they were written, as JavaScript does. It is the `preserve_order` feature, and Cargo turns it on for every crate of a project.
- To remove a key and keep the order of the others, use `shift_remove`. `remove` moves the last key to its place.
- `json!(20) == json!(20.0)` is `false` in Rust. To compare values as a person does, use `Json::is_equal()`.

## Async

- A future that is not awaited does nothing. Work that must continue alone needs a task, and a task needs an owner that waits for it on shutdown.
- Dropping a future cancels it in the middle. Code with more than one step must be safe to stop between them.
- Never hold a lock across an `.await`.
- A time is always a `Duration`, written as `5.seconds()`. A number alone does not say if it is in seconds or milliseconds.
- A function that receives an `async` function takes `impl FnMut() -> Fut`, and not `impl AsyncFnMut()`. With the second, a project cannot call it inside a request. Test it as in `crates/common/tests/inside_a_task.rs`.
- Never block a thread of the runtime. Heavy work, such as password hashing, goes to `spawn_blocking`.
- What touches the disk has an `async` method and a `_sync` twin, as in Node.js: `file.load().await?` and `file.load_sync()?`. Inside a request, use the first.
- A builder that does work is awaited directly, with no `.run()` at the end: `Exec::command("git status").cwd("app").await?`. It implements `IntoFuture`.

## Global state

Facades such as `Log` and `Queue` stay, and they are safe to use from any thread.

The subscriber of `tracing` is installed once, by `LoggerProvider` in its `boot()`, with `LogLayer` and the layers that other packages give to `Log::add_layer()` in their `register()`, as `otel`. No other package installs one. Those layers only receive what passes `LOG_LEVEL`: the events of its levels, and the spans of `info` and above.

A hot path, as a log, never reads `Config` on each call: with many threads, the lock and the shared counters of an `Arc` cost microseconds. It keeps a copy for each thread of what it built from its section, and builds it again when `athenna_config::__private::version()` changes, which happens on each write of the configuration.

Tests run with nextest, which gives each test its own process. This matters: with plain `cargo test`, a fake set by one test was visible to the next one. With nextest it was not.

Each package offers its own fake, such as an in-memory disk or queue.

The examples of the docs run in one process, at the same time. An example that changes a global, such as `Path::set_views()` or `Color::set_enabled()`, is marked `no_run`, and the others never depend on it.

## Strong types from the start

These are expensive to add later, so the first version of `database` already has them:

- `Id<Company>` and `Id<Professional>` are different types, so one never takes the place of the other.
- A column is `User::email`, not a text. A wrong name or type does not compile.
- A transaction that ends without a commit is rolled back.
- Columns with a fixed set of values are enums.

## Docs

Written in simple English, for someone who never opened our site.

- Say what it does, when to use it and when it fails. The compiler refuses a public item without a description.
- Every public function has an example. `cargo xtask docs` checks it, and also refuses two methods of the same type with the same description.
- Examples are compiled as tests, so they are always up to date. Use `no_run` when they need a database or the network. `ignore` and `text` do not count as an example.
- Lines that start with `#` are compiled but not shown. Use them for what the example needs and the reader does not, such as the function around an `.await?`.

```rust
/// Include soft deleted rows in the results.
///
/// By default, queries skip rows that were soft deleted.
///
/// # Examples
///
/// ```no_run
/// # use athenna_database::prelude::*;
/// # async fn example() -> Result<()> {
/// let users = User::query().with_trashed().find_many().await?;
/// # Ok(())
/// # }
/// ```
pub fn with_trashed(self) -> Self
```

## Security

- Values that come from outside are never part of a SQL text, a path or a command. They are bound, checked or refused.
- Tokens, codes and passwords use the random generator of the operating system. There is no other way to create a random text in the framework.
- `APP_KEY` signs and encrypts. It never creates random values, and two uses never share the same derived key. The only exception is `Crypt::hmac()`, which signs with `APP_KEY` as it is, because `String.hash()` of Node.js does so and its results are saved in the databases (decided on 2026-12-24).
- Secrets have a type that prints as `***`, so they do not reach a log by accident. Only the store of `Config` writes their real value in JSON, so `Config::set()` changes one field without losing the others, and that JSON never leaves it. `Crypt::encrypt()` does the same, so a `Secret` field is encrypted with its value, and its JSON only leaves encrypted.
- An error about a variable or a config has its name, never its value.
- Logs write as `***` the values of the fields whose name ends with a name of `logging.hidden`, as `password`, `token` and `authorization`, at any depth and in the query of a URL. The list is in the configuration, so a project adds or removes names.
- An error with status 500 never shows its message or details outside debug mode.
- `unsafe` is denied in the whole repository, with two exceptions that a project never sees:
  - The boot of `core`, when it is written, will give the variables of `.env` to the process, before the runtime starts, so libraries such as the AWS SDK see them. Tests never do it: `.env.test` stays inside Athenna.
  - linkme writes `link_section` to register the sections of the configuration, every service, the providers and the commands. Rust only reports it inside the crate that declares the list, as `athenna-config`, `athenna-ioc` and `athenna-artisan`, and it is allowed only on those statics. A package with a list of its own, as the jobs of `queue`, the tasks of `cron` and the routes of `http`, follows the same rule (decided on 2026-12-27).

## Performance and memory

- Measure before and after, against the Node.js version, with the same work.
- What a project does not enable is not compiled.
- A list or cache that grows with the traffic has a limit.
- Clone only when it is needed, and never a whole row to compare one column.

## Mocks

Decided in the plans of `ioc` and `test`, on 2026-12-24. `#[service]` on the `impl` of a service writes, at the start of each method, a check for a replacement. The check exists only with the feature `testing` of `athenna-ioc`, so a normal build has no trace of it. A project never turns it on by hand: `athenna-test`, or the feature `test` of `athenna`, turns on the `testing` of every package, and it lives only in `[dev-dependencies]`. `full` leaves `test` out for that reason. A release binary built with `full` was checked to have no hook, no fake and no label of a mock.

- A test replaces one method with `Type::mock().method().resolve(value)`, and `Ioc::instance(value)` replaces a whole service.
- The mock and the asserts of its calls are written by `#[service]` in `ioc`, so the asserts are methods of the mock, with one argument for each argument of the method: `find.assert_called_once_with(7)`. They compare the arguments as `{:?}` writes them, and `Match::any()` takes any value. `call.arg::<T>(index)` gives an argument back with its own type.
- With `testing`, the body of each method that a mock can replace runs inside a closure, or an `async` block, so `call.return_value::<T>()` keeps what a `return` or a `?` gives. A normal build runs the body as it is written.
- Each package that talks to the outside gets its fake in itself, behind its own `testing`: `HttpClient::fake()` in `common`. A request that matches no pattern goes to the network, as with nock.
- `test` brings `#[athenna::test]`, the asserts that Rust lacks, and `Mock::restore_all()`, which turns off every mock and fake at once.
- Each test of `cargo nextest run` has its own process, so a mock never leaks from one test to another.

## How a package is done

1. **Plan.** It opens with a before and after: real code from one of our projects, and the same code in Rust. It is approved before anything is written.
2. **Review of the Node.js code.** Look for security problems, waste of memory and time, and things that make no sense anymore. The plan says what is fixed.
3. **Decide the inventory.** Each item becomes `ported`, `replaced` or `dropped`.
4. **Write it**, with the tests of the Node.js version as the specification.
5. **Finish.** The stage is `done`, `cargo xtask check` passes, and `AGENTS.md` has an example of the package.
