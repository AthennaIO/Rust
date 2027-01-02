# athenna-cli

> The `athenna` command: the lint, the map, the guide and the reviews of a Rust project, for people and coding agents.

Part of the [Athenna Framework](https://athenna.io). Today it has `athenna lint`, `athenna check`, `athenna guide`, `athenna map`, `athenna agents`, `athenna ai:review` and `athenna ai:inspect`.

## Install

It needs Rust 1.100 or newer:

```shell
cargo install athenna-cli --locked
```

## Use

In the folder of any Rust project:

```shell
athenna lint             # long files and functions, useless comments, two languages, slop
athenna lint --baseline  # accept what exists today; later the numbers only go down
athenna lint --hints     # long functions that decide a lot; they never fail
athenna check            # format, lint, clippy and tests, showing only what failed
athenna guide            # the pages of the guide, in the version that the project uses
athenna guide http/routing#named-routes # only one section
athenna guide --search "lock"           # the sections that have a word
athenna map              # the routes, commands, services, tables and docs of the project, in short lines
athenna map Orders::find # what it uses, and the routes and commands that end up in it
athenna agents           # the rules, the skills and the helpers for coding agents; run it after an update
athenna ai:review        # reviews the change and the comments of its pull request, with your agent
athenna ai:review --post # writes the findings in the pull request, after you choose them
athenna ai:inspect GET /orders/:id # reads one route from the door to the answer, with your agent
```

The limits are in `Cargo.toml`, and these are the defaults:

```toml
[workspace.metadata.athenna.lint] # or `[package.metadata.athenna.lint]`
language = "en"      # `en`, `pt` or `es`: one in the whole project
glossary = []        # words of the business that are right in any language
function_lines = 200 # the ceiling, whatever the function does
busy_lines = 50      # with more lines and more decisions than these, it is one to look at
busy_decisions = 10
file_lines = 400
comment_lines = 3
doc_lines = 5        # of a `///`, without its examples; a library turns `doc_too_long` off
arguments = 5
nesting = 3
off = []             # rules that do not run
exclude = []         # folders that are not read
```

To turn a rule off in one place, say why:

```rust
// athenna-allow function_too_long: the table of the bank, one line for each code
```
