# Code Quality

> **TL;DR** `athenna check` runs the format, the lint, clippy and the tests, and shows only
> what failed. `athenna lint` finds what makes code hard to read: files that are too long,
> comments that say nothing, two languages mixed. In a project that already exists, start
> with `athenna lint --baseline`.

- [Introduction](#introduction)
- [Checking Everything](#checking-everything)
- [The Lint](#the-lint)
    - [Rules](#rules)
    - [Long Functions](#long-functions)
- [Starting in an Existing Project](#starting-in-an-existing-project)
- [Turning a Rule Off in One Place](#turning-a-rule-off-in-one-place)
- [Settings](#settings)
- [Running in CI](#running-in-ci)

## Introduction

The compiler says if the code works, and clippy says if it is good Rust. Neither says if the
next person will understand it. The lint of Athenna looks at that: sizes, comments, one
language in the whole project, and the leftovers that agents tend to leave behind.

It works in any Rust project, also in one that does not use Athenna. You need the `athenna`
command: see [Installing the Command](agents.md#installing-the-command).

## Checking Everything

One command runs everything that has to pass before the work is ready:

```shell
athenna check
```

It runs the format, the lint, clippy, the tests and the examples of your docs, in this order.
A step that passes is one line, and a step that fails shows its errors. A short answer
matters: it is what your agent reads after every change.

While you are in the middle of something, you may leave the tests out:

```shell
athenna check --no-tests
```

## The Lint

The lint alone only reads your files, and compiles nothing:

```shell
athenna lint
```

It shows each rule once, with what to do and the places:

```text
env_outside_config (1)
  Read the variable in a struct of `src/config`, and use `Config::get` here.
  src/services/order_service.rs:25 this reads a variable of the environment

ignored_error (1)
  Return it with `?`, or write it in the log. When it does not matter, say why in a comment above.
  src/services/order_service.rs:25 `let _ =` hides an error
```

Each rule shows its first 10 places. Use `--all` to see every one, and `--json` in a program.

### Rules

| Rule | What it finds |
| --- | --- |
| `file_too_long` | A file with more than 400 lines of code. |
| `function_too_long` | A function with more than 200 lines of code. |
| `too_many_arguments` | More than 5 arguments. |
| `nested_too_deep` | More than 3 levels, one inside the other. |
| `comment_too_long` | A comment with more than 3 lines. |
| `doc_too_long` | A `///` with more than 5 lines, without its examples. |
| `comment_with_history` | A date, a task or a story, which belong in the commit. |
| `comment_divider` | A line that only draws a section. |
| `commented_code` | Code that was turned into a comment. |
| `mixed_language` | A word out of the language of the project. |
| `env_outside_config` | A variable of the environment read out of `src/config`. |
| `query_in_controller` | A query in a controller, and not in a service. |
| `catch_all_file` | A file that holds anything, as `utils.rs`. |
| `test_without_assert` | A test that checks nothing, so it always passes. |
| `ignored_test` | A test turned off without a reason. |
| `ignored_error` | An error that nobody will see. |
| `repeated_function` | The same function in two places. |
| `unfinished_code` | Code that somebody still has to finish. |
| `allow_without_reason` | A rule turned off without saying why. |

Only the lines with code count, so nobody gains by removing blank lines.

### Long Functions

A long function is not a problem by itself: sometimes one function with 80 lines is the
clearest way to write something. So the lint only fails at 200 lines. Before that, you may
ask which ones are worth a look:

```shell
athenna lint --hints
```

It lists the functions that are long and also decide a lot. A hint never fails. Split a
function when a part has a use of its own, and never just to have fewer lines.

## Starting in an Existing Project

A project that already exists may have hundreds of problems. You do not have to fix them
first. Accept what exists today:

```shell
athenna lint --baseline
```

This writes `lint_baseline.json`, with how many problems each file has. Add it to Git. From
now on only new problems fail. When you fix some, run it again: the numbers only go down.

## Turning a Rule Off in One Place

Sometimes the rule is wrong for one case. Turn it off in the next item, and say why:

```rust
// athenna-allow function_too_long: the table of the bank, one line for each code
fn bank_codes() {
    // ...
}
```

Without the reason, it is a problem too.

## Settings

The settings live in `Cargo.toml`, and these are the defaults, so write only what you change:

```toml
[workspace.metadata.athenna.lint] # or `[package.metadata.athenna.lint]`
language = "en"      # `en`, `pt` or `es`: one in the whole project
glossary = []        # words of your business that are right in any language
function_lines = 200
busy_lines = 50      # with more lines and decisions than these, it is a hint
busy_decisions = 10
file_lines = 400
comment_lines = 3
doc_lines = 5
arguments = 5
nesting = 3
off = []             # rules that do not run
exclude = []         # folders that are not read
```

A project that documents a library usually turns one rule off, with `off = ["doc_too_long"]`.

## Running in CI

Both commands end with an error when something is wrong, so a step of your CI is enough:

```shell
athenna check
```
