---
name: athenna-system-design
description: Use when something is slow, runs twice, gets lost, blocks or has to grow, and when you design payments, webhooks, calls to other services, background work, scheduled tasks, caching, uploads, migrations or a deploy. Gives the simplest solution for each case.
---

# System design

## Start simple

1. **Measure first.** Find what is slow with a number: the log of the requests, the time of the queries.
2. **Take the first step that solves it:** a better query, then an index, then a cache, then work in the background, then more servers.
3. **Say the number that asks for the next step.** Without one, stay where you are. A queue, a cache or a second service is one more thing that breaks.

## Find your case

Open only the file that you need.

| What happens | File |
| --- | --- |
| Two people at the same time, a double order, an event that arrives twice | [same-time.md](same-time.md) |
| A payment, or a webhook of another company | [payments-and-webhooks.md](payments-and-webhooks.md) |
| A call to another service is slow, fails or has a limit | [other-services.md](other-services.md) |
| A request does heavy work, or work gets lost | [background-work.md](background-work.md) |
| Something runs each day or each minute | [scheduled-tasks.md](scheduled-tasks.md) |
| A query or a list is slow, or connections run out | [database.md](database.md) |
| The same data is read all the time, or it is old | [cache.md](cache.md) |
| A large file, a lot of memory or a busy processor | [files-and-memory.md](files-and-memory.md) |
| A table changes, or a deploy stops work in the middle | [migrations-and-deploys.md](migrations-and-deploys.md) |
| A day is wrong, or it fails and nobody knows | [dates-and-monitoring.md](dates-and-monitoring.md) |
| The screen is slow | [frontend.md](frontend.md) |
| Real time, agents of AI, bots, a command, a library, serverless | [kinds-of-application.md](kinds-of-application.md) |

## Five questions for every design

1. What happens if this runs twice?
2. What happens if it stops in the middle?
3. What happens if the other side does not answer?
4. What happens with a hundred times more data?
5. Who finds out that it failed?

## Packages that are not ready yet

The queue, the scheduled tasks, the events, the emails, OpenTelemetry, the models and the migrations of Athenna are not ready yet. The files say what to do today. Before you start, run `athenna guide`: when the package has a page there, use it.
