# Coding with AI Agents

> **TL;DR** Install the `athenna` command and run `athenna agents` in your project. It writes
> the rules and the skills that teach your coding agent to write Athenna code, and
> `athenna check` tells it when the work is ready. Everything is free and runs on your
> computer.

- [Introduction](#introduction)
- [Installing the Command](#installing-the-command)
- [Setting Up a Project](#setting-up-a-project)
    - [What It Writes](#what-it-writes)
    - [Updating](#updating)
- [How an Agent Works](#how-an-agent-works)
- [Reading the Guide](#reading-the-guide)
- [Skills](#skills)
    - [Your Own Skills](#your-own-skills)
- [The Reader](#the-reader)
- [Asking Before Deciding](#asking-before-deciding)
- [Docs of Your Project](#docs-of-your-project)
- [All the Commands](#all-the-commands)

## Introduction

A coding agent, such as Claude Code or Codex, writes better code when it knows three things:
how the framework works, where things are in your project, and when the work is really done.
Without them it guesses an API, opens dozens of files, and says "ready" too early.

Athenna answers the three with one command, `athenna`. It is open source like the rest of
the framework. Most of it uses no AI at all: it only reads your code. The
[reviews](review.md) use the agent that you already have.

Nothing here is only for agents. You may run the same commands yourself.

## Installing the Command

The command is a program of its own, so you install it once in your computer, and not in
each project. It needs Rust 1.100 or newer:

```shell
cargo install athenna-cli --locked
```

The tests of a project run with [nextest](https://nexte.st), so install it too:

```shell
cargo install cargo-nextest --locked
```

## Setting Up a Project

Go to the folder of your project and run:

```shell
athenna agents
```

That is all. The next time your agent opens the project, it already knows the rules.

### What It Writes

| File | What it has |
| --- | --- |
| `AGENTS.md` | The rules, in a block between two marks. The rest of the file is yours. |
| `.agents/skills/` | The [skills](#skills), which an agent opens only when it needs one. |
| `.claude/skills/` | A link to each skill, for Claude Code. |
| `.claude/agents/`, `.codex/agents/`, `.opencode/agents/` | The [reader](#the-reader), a cheaper helper of your agent, and the [reviewer](review.md#asking-your-agent). |
| `.agents/athenna.json` | What was written, so an update knows what you changed. |

Add all of them to Git, so the whole team and every agent follow the same rules.

> **Note** If your project has a `CLAUDE.md`, it needs a line with `@AGENTS.md`, or Claude
> Code does not read the rules. The command warns you when this line is missing.

### Updating

Run `athenna agents` again after you update the command. It replaces what it wrote, and keeps
the files that you changed by hand. To replace those too, use `--force`:

```shell
athenna agents --force
```

## How an Agent Works

With the rules in place, a task usually goes like this:

1. The agent runs [`athenna map`](map.md) to find what the task touches, and opens only
   those files.
2. It reads the section of the guide that it needs, and the skill of the subject.
3. It writes the code and a test that fails without it.
4. It runs [`athenna check`](lint.md#checking-everything), and only says "ready" when it
   passes.
5. You run [`athenna ai:review`](review.md), which looks for what the tests do not see.

You do not have to ask for these steps. They are in the rules.

## Reading the Guide

An agent that learned an old version of a framework invents methods. `athenna guide` shows
this guide in the version that your project uses, and works without internet:

```shell
athenna guide                            # the pages
athenna guide http/routing               # the summary and the sections of one
athenna guide http/routing#named-routes  # only this section
athenna guide --search "lock"            # the sections with this word
```

In a project that does not use Athenna, it only has the pages about this command.

It shows a page in parts, so the agent reads only what it needs. To see a whole page, add
`--all`.

## Skills

A skill is a short text about one decision. The agent knows the list, and opens a skill only
when the task is about it, so they cost almost nothing until then:

| Skill | When the agent reads it |
| --- | --- |
| `athenna-code-placement` | It is about to create a file, or a controller or the whole project is growing. |
| `athenna-validation` | A route, a webhook or a command receives data. |
| `athenna-record-access` | The code reads or changes something that belongs to somebody. |
| `athenna-responses` | A route answers data or an error. |
| `athenna-testing` | It writes a test, or has to prove that a change works. |
| `athenna-system-design` | Something is slow, runs twice, gets lost or has to grow. |
| `athenna-human-in-the-loop` | The request does not say what the business wants. |
| `athenna-project-docs` | A rule of the business, or how the system works, changes. |
| `athenna-review` | You ask for a review, or a pull request has comments. |

### Your Own Skills

You may write skills for your project. Create a folder with a name of your own in
`.agents/skills`, with a `SKILL.md` inside:

```text
---
name: shop-refunds
description: Use when the code refunds an order. Says who may do it, and the limits.
---

# Refunds

Only a manager refunds more than 500.
```

`athenna agents` never touches a skill that it did not write. Claude Code looks for skills in
`.claude/skills`, so link yours there as well:

```shell
ln -s ../../.agents/skills/shop-refunds .claude/skills/shop-refunds
```

## The Reader

To understand a part of a project, an agent reads a lot of code, and pays for all of it with the
price of a large model. `athenna-reader` is a helper in a small model: it finds and reads the
code, and gives back a short answer with the file and the line of each fact. Your agent starts
it by itself, and your tool shows it while it works.

| Tool | Model |
| --- | --- |
| Claude Code | Haiku |
| OpenCode | The one that you choose |
| Codex | No reader |

It uses the account that your tool already has, and it cannot change your code. Codex has no
reader because we measured it there: with the helper, the same questions cost more.

It is cheaper, and it is slower. In our tests with Claude Code, questions about a large
project cost about half with Sonnet as the main model, and took 45 seconds and not 18.
For a small lookup, the agent still reads the code itself. If you prefer the speed, turn it off
in `Cargo.toml` and run `athenna agents` again:

```toml
[workspace.metadata.athenna.agents] # or `[package.metadata.athenna.agents]`
reader = false
```

In OpenCode each person connects other providers, so there is no reader until you choose a cheap
model. `opencode models` lists the ones that you have:

```toml
[workspace.metadata.athenna.agents]
opencode_model = "google/gemini-2.5-flash"
```

The file goes to Git, so choose a model that the whole team has.

## Asking Before Deciding

An agent decides alone how to write the code, but not what your business wants. The rules
tell it to stop and ask you when the request does not say what to do about:

- money, such as a price, a fee or a refund;
- data, such as what to keep and for how long;
- permission, such as who may see or do something;
- deleting something, or a message to a customer.

It also asks before it does something real that is hard to undo. In everything else, it picks
the simplest way and tells you what it assumed.

## Docs of Your Project

The rules of your business are not in the code of a framework, so the agent writes them down
for the next one:

- `docs/business/` has the rules of the business, as how a refund works.
- `docs/architecture/` has how the parts of the system work together.

It reads the page of a subject before it changes it, and updates the page in the same change.
You do not fill any form, and `athenna map` lists these pages.

## All the Commands

The commands with `ai:` call the coding agent of your computer, so they use its tokens. The other ones only read your code:

| Command | What it does | Uses your AI agent |
| --- | --- | --- |
| `athenna agents` | Writes the rules and the skills. | No |
| `athenna guide` | Shows this guide, in the version of your project. | No |
| [`athenna map`](map.md) | Shows where each thing is, and what depends on it. | No |
| [`athenna lint`](lint.md) | Finds what makes the code hard to read. | No |
| [`athenna check`](lint.md#checking-everything) | Runs everything that has to pass. | No |
| [`athenna ai:review`](review.md) | Reviews a change. | Yes |
| [`athenna ai:inspect`](review.md#inspecting-a-route) | Reviews one route that already exists. | Yes |
