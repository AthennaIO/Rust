# Facades

> **TL;DR** A facade is a short name for a service, as `Log::info("...")`, so any code may
> call it without receiving it. Prefer `Inject<T>` inside your services and keep facades
> for what is used everywhere.

- [Introduction](#introduction)
- [Writing a Facade](#writing-a-facade)
- [Facades in Tests](#facades-in-tests)
- [Facades or Injection](#facades-or-injection)

## Introduction

A facade gives a short name to a service, so code anywhere may call it without receiving it,
as in `Log::info("...")`. Behind the facade, the [service container](container.md) gives the
same service as everywhere else.

A facade is a struct whose functions call the service. It is a few lines, and the compiler
checks each of them.

## Writing a Facade

Write a struct without fields, and a function for each method of the service that the facade
offers:

```rust
use athenna::prelude::*;

#[service]
struct Calculator;

impl Calculator {
    fn add(&self, a: u32, b: u32) -> u32 {
        a + b
    }
}

/// The calculator, for code that does not receive it.
pub struct Sum;

impl Sum {
    pub fn add(a: u32, b: u32) -> u32 {
        Ioc::get::<Calculator>().add(a, b)
    }
}

assert_eq!(Sum::add(1, 2), 3);
```

## Facades in Tests

A facade calls the service, so a test replaces the service, and the facade follows. There is
nothing to mock in the facade itself:

```rust
# use athenna::prelude::*;
#[service]
struct Calculator;

#[service]
impl Calculator {
    fn add(&self, a: u32, b: u32) -> u32 {
        a + b
    }
}

pub struct Sum;

impl Sum {
    pub fn add(a: u32, b: u32) -> u32 {
        Ioc::get::<Calculator>().add(a, b)
    }
}

let add = Calculator::mock().add().returns(100);

assert_eq!(Sum::add(1, 2), 100);
assert_eq!(add.count(), 1);
```

See [Replacing Services in Tests](container.md#replacing-services-in-tests) for every way to
replace a service.

## Facades or Injection

Both reach the same service. An `Inject<T>` field shows in the struct what a service depends
on, so prefer it inside your services. A facade fits helpers that are used everywhere, such
as the log, where receiving them in every struct would only add noise.
