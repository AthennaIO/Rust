# cli

> The `athenna` command, installed in the computer, and the `make:*` commands of a project.

- Crate: `athenna-cli`
- Candidates in Rust: clap
- Depends on: [common](common.md), [config](config.md), [artisan](artisan.md), [view](view.md)

## Decisions

Changed on 2026-12-27, with the plan of `artisan`.

- The `athenna` command creates projects with `athenna new`, and updates itself.
- The code of the `make:*` commands, `template:customize` and `configure` lives here, above `artisan` and `view`. The development build of an application receives it, so they run inside the application with `cargo artisan make:controller UserController`, and read its folders and templates.
- They exist only in a development build: the program of production does not carry them.
- A `make:*` also writes the `mod` line of the new file in its parent module, because Rust ignores a file that no module declares.
- The templates are inside the crate, and a project replaces them in the section `rc.templates`.

## To decide in the plan

- From `logger` (decided on 2026-12-25): the `logging.rs` of a new project writes `hidden` under `channels`, with every name of `Logging::default()`, so a project sees the list and changes it.
- From `artisan` (decided on 2026-12-27): where the code of the small `artisan/` crate of the template lives, and how much the `make:*` add to a development build.
- From `artisan` (2026-12-27): the helpers of the `make:*` commands and of `configure`, which write files from templates, change the configuration of the project and install packages, with their tests. The inventory of `artisan` keeps them as pending, "Comes with `cli`".
- From `http` (2026-12-29): the watch of `cargo artisan serve --watch`, in the small `artisan/` crate (see [core](core.md)), and the settings of each command in `rc.commands`, with the keys of Node.js: `serve.watch` and the `destination` of each `make:*`. A new project writes `#[config] fn rc()` in `src/config/app.rs`, beside `app()`, since they are settings of the application (decided on 2026-12-29). The `artisan/` crate builds the application first, then asks its program for `rc.commands.serve.watch`, and reads it again after each build; when a build fails, it keeps the last settings.
- From `validator` (approved on 2026-12-26): the command `make:validator`, which writes a struct with `#[derive(Validate)]`, and its 3 tests.
- From `view` (approved on 2026-12-26): `make:view`, and the templates of the generators are `.edge` files rendered by the view.

## Security

- It never writes outside the project, and asks before it replaces a file.

## Performance and memory

- It does not matter here.
