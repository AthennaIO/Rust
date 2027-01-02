# Directory Structure

> **TL;DR** A new project groups its files by kind: `src/http/controllers`, `src/services`,
> `src/models`. When it grows too much, group them by subject in `src/domains`, as
> `src/domains/orders`, one subject at a time. Athenna finds your code by its attributes, so
> both work, and so does a structure of your own.

- [Introduction](#introduction)
- [The Root Directory](#the-root-directory)
- [By Kind](#by-kind)
- [By Subject](#by-subject)
    - [What Goes Where](#what-goes-where)
    - [The Door of a Subject](#the-door-of-a-subject)
- [When to Change](#when-to-change)
    - [Moving One Subject](#moving-one-subject)
- [A Structure of Your Own](#a-structure-of-your-own)
- [Tests](#tests)

## Introduction

A good structure answers one question fast, for you and for your coding agent: where is this,
and where do I put the next one?

The best answer changes with the size of the project. With ten services, a folder called
`services` is easy to read. With two hundred, it is a list that nobody reads, and one
subject is spread over ten folders. So Athenna has two structures, and a path from the first
to the second.

Nothing here is registered by its folder. `#[controller]`, `#[service]`, `#[command]` and
`#[routes]` work in any file of your project, as long as a `mod` line declares it.

## The Root Directory

| Folder | What it has |
| --- | --- |
| `src/` | Your Rust code, and only code. |
| `resources/` | Your [views](../../view/guide/views.md), styles and texts for the customer. |
| `public/` | The files that the server gives as they are. |
| `storage/` | What your application writes, as uploads and logs. Keep it out of Git. |
| `tests/` | Your [tests](../../test/guide/testing.md). |
| `docs/` | The rules of the business and how the parts work, in `docs/business` and `docs/architecture`. |

## By Kind

This is how a new project starts. Create only the folders that you use:

```text
src/
  main.rs
  lib.rs
  config/
  providers/
  models/
  services/
    order_service.rs
  routes/
    http.rs
    console.rs
  http/
    controllers/
      order_controller.rs
    middlewares/
      authenticate.rs
  console/
    commands/
      refund_late_command.rs
```

The structs of your tables are in `src/models`, and the rules of the business in
`src/services`. What belongs to one way in, as HTTP or the console, is inside the folder of
that way: the controllers are in `src/http/controllers`, and the commands in
`src/console/commands`. A project with an MCP server has `src/mcp/controllers` and `src/mcp/middlewares` too, because a
middleware of HTTP and one of MCP are not the same thing. The services are outside, since
every way in calls the same rules.

## By Subject

In a big project, everything about orders is in one folder:

```text
src/
  main.rs
  lib.rs
  config/
  providers/
  http/
    middlewares/
      authenticate.rs
  domains/
    orders/
      mod.rs
      order.rs
      order_service.rs
      http/
        routes.rs
        order_controller.rs
      console/
        refund_late_command.rs
    customers/
      mod.rs
      customer_service.rs
      exams/
```

Here a domain is a whole subject of your business, with its controllers too. When one grows,
it may have another inside, as `customers/exams`.

To see the project by kind again, run `athenna map`: it lists every route, command, service
and middleware, wherever they are. See [Project Map](../../cli/guide/map.md).

### What Goes Where

Ask one question: **does it belong to only one subject?**

- **Yes:** it goes in the folder of the subject, also a middleware that only orders use.
- **No, it serves all of HTTP, MCP or the console:** it goes in `src/http`, `src/mcp` or
  `src/console`.
- **Two subjects use it:** it goes in the one that owns the data, and the other one calls its
  service.

Each subject may have its own function with `#[routes]`. Athenna calls all of them:

```rust standalone_crate
use athenna::prelude::*;

#[routes]
pub fn orders() {
    Route::get("/orders", async |ctx: Context| ctx.response.send(json!([])));
}
```

### The Door of a Subject

The `mod.rs` of a subject says what the other ones may use. Keep its modules private, and
export only what others call:

```rust,ignore
// src/domains/orders/mod.rs
mod console;
mod http;
mod order;
mod order_service;

pub use order::Order;
pub use order_service::OrderService;
```

If the code of `customers` uses something that `orders` does not export, it does not compile.
The routes and the commands need no export: Athenna finds them.

## When to Change

Stay by kind while you find things easily. Think about `src/domains` when:

- a folder, as `src/services`, has more than about 30 files;
- a small change in one subject makes you look for files in many long folders.

The number is a hint, not a limit. If you use a [coding agent](../../cli/guide/agents.md), it
learns this from the skills of Athenna: it suggests the change when the time comes, and waits
for your yes.

Folders do not fix everything. A service of ten thousand lines that half of the project uses
is still one after you move it.

### Moving One Subject

You do not need to stop the project. The two structures live together while you move:

1. Choose a subject that few others use.
2. Create `src/domains/<subject>/`, and move its files with `git mv`.
3. Fix the `mod` and `use` lines. The compiler shows each one that is missing.
4. Run your tests, and commit only the move.
5. Go to the next subject.

Put new subjects in `src/domains` from the first day. What is still by kind may wait.

## A Structure of Your Own

Your project may use other folders. Write the rule in the `AGENTS.md` of your project, out of
the block of Athenna, so your agent follows it and `athenna agents` never changes it:

```text
## Folders

Each product has its own folder in `src/products`.
```

A few helpers know the default folders, as `Path::views()` and `Path::storage()`. To change
one, see [Changing a Folder](../../common/guide/files.md#changing-a-folder). And keep what
reads the environment in `src/config`, where the [lint](../../cli/guide/lint.md) expects it.

## Tests

Cargo builds each file of `tests/` as a program of its own, and does not look inside its
folders. Write one file for each subject, as `tests/orders.rs`, in the two structures. What
many of them use goes in a folder, as `tests/support/mod.rs`.
