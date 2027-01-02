# Code Review

> **TL;DR** Ask your coding agent for a review, and you see each reviewer work in your own tool.
> In the terminal, `athenna ai:review` does the same, with security first. `athenna ai:review --post` writes what it found in the pull request,
> after you choose the comments. `athenna ai:inspect GET /orders/:id` reviews one route that
> already exists.

- [Introduction](#introduction)
- [Asking Your Agent](#asking-your-agent)
- [Reviewing a Change](#reviewing-a-change)
    - [The Reviewers](#the-reviewers)
    - [Choosing the Subjects](#choosing-the-subjects)
    - [Choosing the Agent](#choosing-the-agent)
- [Comments of the Pull Request](#comments-of-the-pull-request)
- [Writing in the Pull Request](#writing-in-the-pull-request)
- [Inspecting a Route](#inspecting-a-route)
- [Time and Cost](#time-and-cost)
- [Privacy and Safety](#privacy-and-safety)

## Introduction

Tests prove what somebody thought of testing. A review looks for the rest: the customer who
changes the number in the address and sees the order of another one, the query that gets slow
with a hundred thousand rows, the message that goes twice.

The review runs on your computer, in the account that your agent already has. Athenna charges nothing for it. You need the `athenna` command: see
[Installing the Command](agents.md#installing-the-command).

There are two ways, with the same reviewers and the same texts:

| Way | Use it |
| --- | --- |
| [Asking your agent](#asking-your-agent) | While you work, in Claude Code, Codex or OpenCode |
| [`athenna ai:review`](#reviewing-a-change) | In the terminal, or to write in the pull request |

## Asking Your Agent

After `athenna agents`, ask in your own words:

```text
Review my change.
Review only the security of GET /orders/:id.
```

Your agent starts one helper, `athenna-reviewer`, for each subject, and your tool shows them
while they read. Then one more tries to prove that each finding is wrong, and you get what is
left. They use the model of your conversation.

The agent takes the texts from `athenna ai:review --prepare`, which writes them in
`target/athenna/review` and calls no AI. Any other agent that reads files may use them too.

Two things are different from the command:

- The agent follows instructions, and it may forget a step. The command always does all of them.
- Codex blocks the internet for the commands that it runs, so the comments of the pull request
  are not read there, and the review tells you. For them, run the command in your terminal.

## Reviewing a Change

In your branch, run:

```shell
athenna ai:review
```

It compares your branch with the one that receives the change, and includes what has no
commit yet. To compare with another one, use `--base`:

```shell
athenna ai:review --base main
```

### The Reviewers

Five reviewers read the change at the same time:

- two of security: who can see and do each thing, and what an attacker would send;
- one of data, such as what happens when two requests come together;
- one of performance, which only reports what grows with your data or with your users;
- one of quality.

Then another one tries to prove that each finding is wrong, and only what is left is shown.
A finding also has to point to a line that exists. This removes most of the false alarms, but
a review is still an opinion: you decide.

### Choosing the Subjects

To spend less, ask only for what matters in this change:

```shell
athenna ai:review --only security,data
```

The subjects are `security`, `data`, `performance`, `quality` and `comments`.

### Choosing the Agent

The first agent installed is used. You may choose the agent and the model:

```shell
athenna ai:review --with codex
athenna ai:review --with claude --model sonnet
```

The command works with Claude Code and Codex. For any other agent, see
[Asking Your Agent](#asking-your-agent). For a program, `--json` gives the result.

## Comments of the Pull Request

When your branch has an open pull request, one more reviewer checks the comments that are
still open, of people and of bots, against the code. It says which ones to fix, which ones a
person has to decide, which ones do not hold and which ones are solved.

This needs the command [`gh`](https://cli.github.com), already in your account. Without it,
the review goes on and tells you that the comments were not read. For another pull request,
use `--pr 42`.

## Writing in the Pull Request

To share the findings with your team, add `--post`:

```shell
athenna ai:review --post
```

The comments sound like a colleague talking, in the language of the pull request. Before
anything is sent, you read all of them, choose which ones go and confirm. It needs a person in
the terminal, so an agent cannot publish alone.

They go as one review with your account, and it says once that an AI helped to write it. It
never approves and never blocks the pull request. What somebody already said is not repeated.

## Inspecting a Route

A review sees only what changed, so an old problem stays hidden. To look at a route as it is
today, use `athenna ai:inspect`:

```shell
athenna ai:inspect GET /orders/:id
```

It follows the route from the door to the answer, shows each step, and the same reviewers read
these files. It takes `--only`, `--with`, `--model` and `--json`, as the review does.

To only see the steps, without an AI, use the [map](map.md#one-route).

## Time and Cost

Both ways use your agent, so they spend what you pay for it. In our tests with small
changes, one review took between 1 and 2 minutes and cost between US$ 0.40 and 0.60. A large
change takes longer and costs more, and a smaller change also gets a better review.

This is why `athenna check` does not run it: run it when the work is ready.

## Privacy and Safety

- **It only reads.** The reviewers do not change your files. `--prepare` writes its texts in
  `target/`, which Git ignores, and `--post` writes in the pull request, after you confirm.
- **Your code goes to your agent**, as in any other task that you give to it, and to nobody
  else.
- **Keys are found without an AI.** A key or a password in the change is hidden before the
  text goes to the reviewers, and is never written in the pull request. Files such as `.env`
  stay out. A key that was in the code is no longer a secret, so change it.
- **Security in a public repository** comes not chosen in `--post`, with a warning, because
  everybody would read it before you fix it.
- **A reviewer that fails is not silence.** It shows as `DID NOT RUN`, and the command ends
  with an error, so a review that broke never looks like a clean one.
