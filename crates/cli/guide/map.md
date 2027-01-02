# Project Map

> **TL;DR** `athenna map` shows the routes, commands, services, tables and docs of your
> project in short lines. Give it a route, a function or a table, as
> `athenna map OrderService::refund`, and it shows what that one uses and every route and
> command that depends on it.

- [Introduction](#introduction)
- [The Whole Project](#the-whole-project)
- [One Route](#one-route)
- [What Depends on a Function](#what-depends-on-a-function)
- [Who Uses a Table](#who-uses-a-table)
- [Finding by Text](#finding-by-text)
- [When It Is Not Sure](#when-it-is-not-sure)
- [Reading It from a Program](#reading-it-from-a-program)
- [How Much It Saves](#how-much-it-saves)

## Introduction

"If I change this function, what breaks?" To answer it, a person or an agent opens file after
file. The map answers in one command.

It only reads your code. It uses no AI, compiles nothing, so it also works while the project
does not compile, and saves no file, so it is never out of date.

You need the `athenna` command: see
[Installing the Command](agents.md#installing-the-command).

## The Whole Project

Without anything else, the map shows one line for each thing, with the place of each one:

```shell
athenna map
```

```text
ROUTES
  GET /v1/orders/:id > OrderController::show  [auth]  src/http/controllers/order_controller.rs:12
  POST /v1/orders/:id/refund > OrderController::refund  [auth]  src/http/controllers/order_controller.rs:16
COMMANDS
  orders:refund_late: RefundLate  src/console/commands/refund_late_command.rs:7
SERVICES
  OrderService: find, refund  src/services/order_service.rs:6
  PaymentService: refund  src/services/payment_service.rs:4
MIDDLEWARES
  auth: Authenticate  src/http/middlewares/authenticate.rs:4
DOCS
  docs/business/refunds.md: Refunds
TABLES
  orders, sessions
```

The routes come with the prefixes and the middlewares of their groups.

## One Route

Give it a route to see everything that runs, in order:

```shell
athenna map POST /v1/orders/:id/refund
```

```text
POST /v1/orders/:id/refund  src/routes/http.rs:9
  runs before: auth
  in total, at any depth:
    reads: sessions
    changes: orders
    calls other services: pay.example.com
    nothing is in doubt: each call that it found was followed
  > Authenticate::handle  src/http/middlewares/authenticate.rs:7
      reads: sessions
  > OrderController::refund  src/http/controllers/order_controller.rs:16
    > OrderService::refund  src/services/order_service.rs:15
        changes: orders
      > OrderService::find  src/services/order_service.rs:11
          reads: orders
      > PaymentService::refund  src/services/payment_service.rs:7
          calls: pay.example.com
```

The name of a parameter does not matter: `/v1/orders/:order_id/refund` is the same route. In
the total, a table that is read and changed shows only in `changes`.

The steps go 6 functions deep, and the total has no limit.

## What Depends on a Function

Before you change a function, ask who uses it:

```shell
athenna map OrderService::refund
```

The end of the answer has who calls it, and every route and command that ends up in it:

```text
  used by:
    RefundLate::handle  src/console/commands/refund_late_command.rs:12
    OrderController::refund  src/http/controllers/order_controller.rs:16
  reached from, also through others:
    POST /v1/orders/:id/refund
    command orders:refund_late
```

So a change in `refund` is also a change in the command `orders:refund_late`, which is easy
to forget. You may ask for a whole type too, with `athenna map OrderService`.

## Who Uses a Table

The name of a table shows who reads it and who changes it:

```shell
athenna map orders
```

```text
table orders
  used by:
    OrderService::refund  src/services/order_service.rs:15  changes it
    OrderService::find  src/services/order_service.rs:11  reads it
  reached from, also through others:
    GET /v1/orders/:id
    POST /v1/orders/:id/refund
    command orders:refund_late
```

The map finds the tables of `Database::table()` and of the SQL that you write in your code.

## Finding by Text

Any other text filters the map, so you find a subject without knowing the exact name:

```shell
athenna map refund
```

## When It Is Not Sure

The map reads the code without the compiler, so some things it cannot know. It shows them as
a doubt, and never guesses:

```text
  not sure: charge() in line 33 may be CardPayment::charge or BankPayment::charge
```

These are the usual reasons:

- the type is only known when the program runs, as in `&dyn Payment` or a generic;
- the name of a table, of a command or of an address is in a variable;
- a macro of your project writes the code;
- a file is not valid Rust at this moment.

Check only these places by hand. When there is none, the map says that nothing is in doubt.

> **Note** One case passes without a doubt: a function with a very common name, as
> `create()`, called in a value that came from a library.

## Reading It from a Program

Add `--json` to use the map in a script:

```shell
athenna map GET /v1/orders/:id --json
```

Agents read the text and the JSON equally well. The text is the default, because you read it
too.

## How Much It Saves

We measured the map with Claude Sonnet, in a project of 24 services that we generated. The
answers were right with and without it. What changes is the price:

| Task | Without the map | With the map |
| --- | --- | --- |
| Questions about what depends on what | 107 thousand tokens | 30 thousand tokens |
| A change in the code and in its docs | US$ 0.33, 65 seconds | US$ 0.26, 53 seconds |

Each question ran 4 times and the change ran 17 times, and the table has the averages. Your
project will give other numbers.
