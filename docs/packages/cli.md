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
- A project has one of two layouts (decided on 2027-01-02): by kind, as in Node.js, which is how a new one starts, or by subject, in `src/domains`, for a big one. A rule that the project wrote wins over both. What serves a whole channel is in `src/http`, `src/mcp` and `src/console` in the two. The agent suggests the change and waits for a yes, and nothing moves files alone. The page is `crates/core/guide/structure.md`, and the skill `athenna-code-placement`. `Path::storage()` is `storage`, at the root, and not `src/storage` as in Node.js: what the application writes is not code.
- A `make:*` also writes the `mod` line of the new file in its parent module, because Rust ignores a file that no module declares.
- The templates are inside the crate, and a project replaces them in the section `rc.templates`.

### `athenna lint` and `athenna check`

Approved on 2027-01-01, and new: Node.js had neither.

- This repository runs the lint in `cargo xtask check`, with its settings in the `Cargo.toml` of the root and what it already had in `lint_baseline.json`.
- They are for people, for CI and for coding agents, which may only say "ready" when `athenna check` passes.
- `lint` reads the files with `syn` and compiles nothing, so it takes a few seconds in a repository of 350 files. What needs types stays with clippy, which `check` runs.
- The sizes are checked by `lint`, and not by clippy, whose limits live in another file and cannot go in the baseline. Only the lines with code count, so nobody saves a line by removing a blank one.
- A long function is not a problem by itself: the problem is one that collects many responsibilities, and sometimes even that is the simplest code. So more than 50 lines and 10 decisions is only a hint, which never fails, and the ceiling is 200 lines. Code is split when a part has a use of its own, never to reach a number.
- The other defaults: 400 lines in a file without its tests, 3 in a comment, 5 in a description without its examples, 5 arguments and 3 levels.
- The description of an item, `///`, is documentation and not a comment. It has a rule of its own, `doc_too_long`, which a library turns off, as this repository does. What is missing in the docs is checked by `missing_docs` and `cargo xtask docs`.
- A project has one language, `en`, `pt` or `es`, and `en` is the default. The words of Rust and Athenna are right in any of them, and `glossary` has the ones of the business.
- The settings are in `[workspace.metadata.athenna.lint]`, or `[package.metadata.athenna.lint]`, of `Cargo.toml`.
- `// athenna-allow rule_name: the reason` turns a rule off in the next item. Without the reason, it is a problem too.
- `athenna lint --baseline` writes `lint_baseline.json`, with how many problems each file already has. Later it only lets the numbers go down.

### `athenna guide` and `athenna agents`

Approved on 2027-01-01, and new: Node.js had neither.

- `guide` reads the folder `guide` of each package of Athenna that `cargo metadata` finds in the project, so it shows the version in use and needs no internet. The pages are not inside the program, whose version may be another one. Only the four pages about this command are, because the project does not depend on it.
- It shows a page in parts: first the summary and the sections, then only the section asked. It leaves out the lines that only the compiler needs, and turns the links between pages into names that it takes.
- `agents` writes a block between two marks in `AGENTS.md`, the skills in `.agents/skills`, which most of the tools read, and a link to each one in `.claude/skills`. It creates no `CLAUDE.md`, because Claude Code reads `AGENTS.md` when there is none, and only warns when the one that exists does not import it.
- `agents` also writes `athenna-reader`, a helper in a small model that finds and reads code (approved on 2027-01-01): `.claude/agents` with Haiku, and `.opencode/agents` only with `opencode_model`, because each person has other providers there. `reader = false` in `[workspace.metadata.athenna.agents]` turns it off.
  - It is a helper of each tool, and not a command that calls a model. The person sees it work, and it needs no internet inside a sandbox.
  - The idea comes from the plugin `shunt` of Spotify, which blocks long reads and sends them to a small model. Here nothing is blocked.
  - Claude Code decides by the description of the helper, so `AGENTS.md` does not speak of it. With a soft description it was never used, and with this one in every large question (40 of 40) and in none of 6 small lookups.
  - Questions about this repository, with Sonnet, mean of each: US$ 0.144 and 18 s without it (12 runs), US$ 0.068 and 45 s with it (16 runs).
  - Codex has no reader. Its `spawn_agent` (0.178) has no field for the type of agent, so it started a copy of itself in the large model. Told to use GPT-6 Luna, it did, and it still cost more: about US$ 0.09 for each question and not 0.075, because the main agent reads its own history again in each step.
  - OpenCode needs the rule in `AGENTS.md`, which is there only with `opencode_model`, and says that it is not for other tools. With it, the reader started in 3 of 3 questions, and without it in none of 4. Codex skipped it, in 3 of 3.
  - OpenCode 1.18 ignores the list `permissions` of its new documentation, so the file uses the map `permission`, which was tested.
- `.agents/athenna.json` has the SHA-256 of each file written. A file that somebody changed stays, and `--force` replaces it. It goes in the Git of the project.
- A skill is about one choice, gives the answer and sends to the section of the guide. The tests refuse one that sends to a section that does not exist, and `cargo test --doc` compiles its examples, in `crates/athenna/src/skills.rs`.
- The rules on how to work follow the ideas of Andrej Karpathy on coding with agents, in our own words.
- A person is asked only about what costs much when it is wrong: money, data, permission, deleting and messages to customers. The agent writes the docs of the project, in `docs/business` and `docs/architecture`, in the same change as the code. Nobody fills a form (decided on 2027-01-01).

### `athenna map`

Approved on 2027-01-01, and new: Node.js did not have it.

- It shows where each thing of a project is, so an agent opens only the files that it needs. It uses no AI, compiles nothing and writes no file: it reads the code each time, so it is never old.
- `athenna map` is the whole project, one line for each thing. With a route, a function, a type, a table or a command, it shows what that one uses and who uses it, until the routes and the commands. Any other text filters the lines.
- It follows the types that the code writes: fields, `Inject`, `Ioc::get`, parameters and what the functions return. It has no compiler behind it, so a call whose type is not written is shown as a doubt, with the functions that it may be. It is never a guess, and never left out in silence.
- It also says what does not exist, as "calls other services: nothing". Without it, the agents opened the files to be sure.
- The ways go 6 functions deep. The totals and "reached from" have no limit.
- What a reader of code cannot follow is a doubt too: a macro of the project, a generic type, a function in a parameter, or a table, a query, a command or an address that only exists when it runs. One thing stays out without a doubt: a call with a very common name, as `create()`, on a value that came from a library.
- The middlewares of every request, with `global` or from `Server::middleware()`, are in the way of each route.
- Text is the default, because a person reads it too. `--json` is for programs, and costs an agent about the same.
- We measured it with Claude Sonnet on a generated project of 24 services, written as the guide teaches, where the map had no doubts. The answers were as right without the map, so what changes is the price:
  - 3 questions about what depends on what, 4 times each: 107 thousand tokens on average without the map, 30 thousand with the text and 27 thousand with the JSON.
  - A change in the code and its docs, 17 times each, with the map only in the rules: 23% cheaper and 18% faster, with about the same tokens.

### `athenna ai:review`

Approved on 2027-01-01, and new: Node.js did not have it.

- `ai:` marks the commands that call the coding agent of the person, so they use its tokens (decided on 2027-01-01). The other ones only read the code.
- It runs in the computer of who made the change, with the agent that the person already has: Claude Code or Codex.
- `--prepare` writes the same texts in `target/athenna/review` and calls no AI. The skill `athenna-review` gives each file to a helper `athenna-reviewer`, so the person sees them work, and it works in OpenCode and inside the sandbox of Codex, which blocks the internet for commands (approved on 2027-01-01). It took the place of `--prompt`, which printed everything in one text.
  - In a change with planted mistakes, the command and the helpers of Claude Code found the same 7 problems, twice each, for about the same time and US$ 0.51 and 0.37. Codex, and OpenCode with a free model, found 6 of them in one run each, without the missing tests.
  - The command stays: it always runs the last check, and `--post` and a CI need it.
- It compares with the branch that receives the change, and takes what has no commit yet too. Files that usually have secrets, as `.env`, and generated ones stay out.
- There are five reviewers: two of security (who can see and do it, and what an attacker sends), data, performance and quality. Each one gets the skills of its subject, so the review asks for what the skills teach. `--only security` runs only some, which is faster and costs less.
- Security is the strongest part: a finding says who sends what and what they get, and it only falls with the proof of what stops the attack.
- Performance only reports what grows with the data or with the people, with a number. It never asks for small gains, as a `clone()`.
- Keys and passwords in the change are found by the program, without an AI, and hidden in the text that the reviewers get. They may still open the file, so the key has to be changed anyway.
- Another reviewer then tries to prove that each finding is wrong. A finding also needs the exact text of a line that exists, or it is thrown away.
- When the branch has an open pull request and `gh` may read it, one more reviewer checks each open comment, of a person or of a bot, against the code: to fix, for a person to decide, does not hold, or already solved. Without access, the review goes on and says why the comments were not read.
- It only reads, unless the person asks for `--post`. It never answers, resolves or approves anything in the pull request, and the reviewers cannot write: Claude Code gets only the tools that read files, and Codex runs in its `read-only` sandbox.
- The change and the comments are texts of other people, so they go between marks that the text cannot know, and the reviewers are told to never follow them.
- A reviewer that fails shows as `DID NOT RUN`, and the command ends with an error: it is never a clean review.
- It is not in `athenna check`, because it costs and its answer changes.
- It reads only GitHub today. GitLab needs `glab`, and nobody asked for it yet.

#### `athenna ai:review --post`

Approved on 2027-01-01. It writes the findings in the pull request, so the rest of the team sees them too.

- The comments sound like a colleague talking, in the language of the pull request: what happens, when, and one idea to fix it. No title, no label and no list. One more agent writes them, after the check of the findings.
- The person reads all of them, chooses which ones go, and says yes. The important ones come chosen. Without a terminal it refuses, so an agent cannot publish alone.
- They go as one review, with the account of the person in `gh`, each one in its line. A line that the pull request does not show goes in the text of the review. It never approves and never blocks.
- The review says once, at its end, that it was written with the help of an AI. The comments do not repeat it.
- What somebody already said there, also in a closed comment, is not said again.
- A key or a password never goes, because it would show where it is. In a public repository, a problem of security comes not chosen, with a warning.
- The code has to be the same as the one of the pull request: everything with a commit and pushed.

### `athenna ai:inspect`

Approved on 2027-01-01, and new: Node.js did not have it.

- `athenna ai:inspect GET /orders/:id` reads one route as it is today, from the door to the answer. `athenna ai:review` sees only what changed, so an old problem needs this one.
- A first agent finds the route and its steps: groups, middlewares, controller, services, queries and what runs later. Each step is shown, and needs the exact text of a line that exists.
- Then the five reviewers of `athenna ai:review` read these files, and the last one tries to prove that each finding is wrong. `--only`, `--with`, `--model` and `--json` are the same.
- A route that is not found is an error with the ones that look like it, and never a route without problems.
- It reads the code and does not run the project, so it works when the project does not compile. The steps are what an agent understood, and `route:list` has the exact list of the routes.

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
