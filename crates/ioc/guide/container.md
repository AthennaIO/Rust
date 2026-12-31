# Service Container

> **TL;DR** Put `#[service]` on a struct and receive it anywhere with a field of type
> `Inject<T>`. Athenna creates it once and shares it. A service that does not exist does
> not compile, and a test may replace any of them.

- [Introduction](#introduction)
- [Creating Services](#creating-services)
    - [Services With Dependencies](#services-with-dependencies)
    - [Services That Need Each Other](#services-that-need-each-other)
    - [Reading the Configuration](#reading-the-configuration)
    - [Services Built With Code](#services-built-with-code)
    - [A New Value Each Time](#a-new-value-each-time)
- [Using Services](#using-services)
    - [Finding Services by Name](#finding-services-by-name)
- [Checking the Services](#checking-the-services)
- [Replacing Services in Tests](#replacing-services-in-tests)
    - [Replacing a Whole Service](#replacing-a-whole-service)
    - [Replacing a Method](#replacing-a-method)
    - [Answering One Call](#answering-one-call)
    - [Watching the Calls](#watching-the-calls)
- [Services and State](#services-and-state)

## Introduction

Most applications have values they build once and use everywhere: a client of your payment
provider, a repository of users, a calculator that knows your taxes. Athenna's service
container creates them for you, the first time something needs them, and gives the same
value to everybody after that.

A service is a struct with `#[service]`. Another service receives it in a field of type
`Inject<T>`, so the struct itself says what it depends on:

```rust
use athenna::prelude::*;

#[service]
struct Users;

impl Users {
    fn name(&self, id: u32) -> String {
        format!("user {id}")
    }
}

#[service]
struct Greeter {
    users: Inject<Users>,
}

impl Greeter {
    fn greet(&self, id: u32) -> String {
        format!("Hello, {}!", self.users.name(id))
    }
}

assert_eq!(Ioc::get::<Greeter>().greet(1), "Hello, user 1!");
```

A service that does not exist does not compile, so a typo never reaches production.

## Creating Services

Add `#[service]` to a struct. When the container creates it, each field gets a value:

| Field | Receives |
| --- | --- |
| `Inject<T>` | The service `T` |
| `Section<T>` | A [section of the configuration](../../config/guide/configuration.md#your-own-configuration-sections) |
| `#[value("key")]` | One value of the configuration |
| Anything else | The default of its type |

Creating a service never fails and never waits. When a service needs to connect to something
before it is used, do it in the `boot()` of a [service provider](providers.md#the-boot-method).

### Services With Dependencies

You may receive any number of services. An `Inject<T>` is found the first time your code
uses it, as if it were the service itself:

```rust
# use athenna::prelude::*;
#[service]
struct Payments;

impl Payments {
    fn charge(&self, cents: u32) -> String {
        format!("charged {cents}")
    }
}

#[service]
struct Checkout {
    payments: Inject<Payments>,
}

impl Checkout {
    fn pay(&self) -> String {
        self.payments.charge(1990)
    }
}

assert_eq!(Ioc::get::<Checkout>().pay(), "charged 1990");
```

### Services That Need Each Other

Because each `Inject<T>` waits for its first use, two services may receive each other:

```rust
# use athenna::prelude::*;
#[service]
struct Orders {
    payments: Inject<Payments>,
}

#[service]
struct Payments {
    orders: Inject<Orders>,
}

impl Orders {
    fn total(&self) -> u32 {
        10
    }
}

impl Payments {
    fn refund(&self) -> String {
        format!("refunded {}", self.orders.total())
    }
}

assert_eq!(Ioc::get::<Payments>().refund(), "refunded 10");
```

### Reading the Configuration

`#[value("key")]` fills a field with one value of the configuration, by its key. With
`default`, a missing key gives that value instead. A field of type `Section<T>` receives a
whole section:

```rust
# use athenna::prelude::*;
#[service]
struct Mailer {
    #[value("app.name")]
    from: String,

    #[value("app.mailer.retries", default = 3)]
    retries: u32,

    app: Section<App>,
}

let mailer = Ioc::get::<Mailer>();

assert_eq!(mailer.from, "Athenna");
assert_eq!(mailer.retries, 3);
assert_eq!(mailer.app.locale, "en");
```

The service reads the configuration when it is created. A change made later with
`Config::set()` does not reach it.

### Services Built With Code

When a service needs code to be created, write a function that returns it, and add
`#[service]` to the function:

```rust
# use athenna::prelude::*;
struct Taxes {
    rate: f64,
}

#[service]
fn taxes() -> Taxes {
    let rate = if Config::get::<App>().locale == "en" { 0.1 } else { 0.2 };

    Taxes { rate }
}

assert_eq!(Ioc::get::<Taxes>().rate, 0.1);
```

### A New Value Each Time

By default, a service is created once and shared by the whole application. When each use
needs a new value, write `#[service(transient)]`:

```rust
# use athenna::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};

static CREATED: AtomicU32 = AtomicU32::new(0);

struct Ticket {
    number: u32,
}

#[service(transient)]
fn ticket() -> Ticket {
    Ticket { number: CREATED.fetch_add(1, Ordering::SeqCst) }
}

assert_ne!(Ioc::get::<Ticket>().number, Ioc::get::<Ticket>().number);
```

A transient service is created once for each field `Inject<T>` and for each `Ioc::get()`,
and that value stays while its owner lives.

> [!NOTE]
> By default, a service is one value
> for everybody, because a service cannot change its own fields. Use `transient` only when a
> service keeps something of its own.

## Using Services

Inside a service, receive the others in fields. Anywhere else, such as in a command or in a
test, you may ask the container with `Ioc::get()`:

```rust
# use athenna::prelude::*;
#[service]
struct Users;

impl Users {
    fn count(&self) -> usize {
        3
    }
}

let users = Ioc::get::<Users>();

assert_eq!(users.count(), 3);
```

### Finding Services by Name

In code, a service that does not exist does not compile, so you never need to ask the
container first. For code that only knows a name, such as a command that shows what the
application has, you may use `Ioc::has()` and `Ioc::list()`:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::ioc::Lifetime;

#[service(transient)]
struct Invoices;

assert!(Ioc::has("Invoices"));
assert!(!Ioc::has("Payments"));

let invoices = Ioc::list()
    .into_iter()
    .find(|service| service.name.ends_with("::Invoices"))
    .unwrap();

assert_eq!(invoices.lifetime, Lifetime::Transient);
```

`Ioc::has()` takes the whole path of the type, such as `my_app::services::Invoices`, or only
its name, which finds an `Invoices` of any module. `Ioc::list()` gives every service sorted by
its path, with its lifetime. Both only know the services that are in your binary: Rust leaves
out a crate that nothing uses, as [Finding Providers](providers.md#finding-providers) explains.

## Checking the Services

`#[value("key")]` cannot be checked by the compiler, because the configuration comes from the
environment. When the application starts, `Ioc::check()` reads every `#[value]` of every
service, and lists all the problems at once:

```rust standalone_crate
# use athenna::prelude::*;
#[service]
struct Mailer {
    #[value("app.nmae")]
    from: String,
}

let error = Ioc::check().unwrap_err();

assert!(error.to_string().contains("`Mailer.from`: `app.nmae` is not a configuration"));
```

A key that does not exist stops the application, unless the field has a `default`. The
messages have the names of the services and of the keys, never the values, so they are safe
to log.

## Replacing Services in Tests

In a test, you may replace a whole service, or only some of its methods, so your tests never
call the real payment provider.

A replacement lasts until the end of the program, for every thread. Run your tests with
`cargo nextest run`: each test runs in its own process, so a replacement in one test never
reaches another.

### Replacing a Whole Service

`Ioc::instance()` makes a value of your own the service, from now on:

```rust
# use athenna::prelude::*;
#[service]
struct Prices {
    #[value("app.prices.fee", default = 5)]
    fee: u32,
}

Ioc::instance(Prices { fee: 9 });

assert_eq!(Ioc::get::<Prices>().fee, 9);

Ioc::clear();

assert_eq!(Ioc::get::<Prices>().fee, 5);
```

Whoever already received the service keeps the old value, so call it before the code that
uses the service. `Ioc::clear()` forgets every service and every instance.

### Replacing a Method

Add `#[service]` to the `impl` of the service too. Then a test may replace one method with
`Type::mock()`, and every other method keeps working:

```rust
# use athenna::prelude::*;
#[service]
struct Users;

#[service]
impl Users {
    async fn find(&self, id: u32) -> Result<String> {
        Ok(format!("user {id}"))
    }
}

Users::mock().find().resolve("Ana".to_string());

# tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
assert_eq!(Ioc::get::<Users>().find(7).await?, "Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`Type::mock()` exists only with the feature `test`. Turn it on for your tests alone, in
`[dev-dependencies]`, so a normal build has no trace of it:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["ioc"] }

[dev-dependencies]
athenna-framework = { version = "0.1", features = ["ioc", "test"] }
```

The method may answer in these ways:

| Method | Answers every call with |
| --- | --- |
| `returns(value)` | The value |
| `returns_with(function)` | What the function returns. It receives the arguments of the call |
| `resolve(value)` | `Ok(value)` |
| `reject(error)` | `Err(error)` |
| `spy()` | What the method itself returns, while the calls are counted |

`reject()` fails every call with the error:

```rust
# use athenna::prelude::*;
#[service]
struct Users;

#[service]
impl Users {
    fn name(&self, id: u32) -> Result<String> {
        Ok(format!("user {id}"))
    }
}

Users::mock().name().reject(Exception::new("the API is down").status(503));

let error = Ioc::get::<Users>().name(7).unwrap_err();

assert_eq!(error.status, 503);
```

`returns_with()` receives the arguments, with their own types, so the answer may depend on
them:

```rust
# use athenna::prelude::*;
#[service]
struct Prices;

#[service]
impl Prices {
    fn of(&self, product: &str, amount: u32) -> u32 {
        0
    }
}

Prices::mock().of().returns_with(|product, amount| match product {
    "coffee" => 5 * amount,
    _ => 10 * amount,
});

assert_eq!(Ioc::get::<Prices>().of("coffee", 2), 10);
assert_eq!(Ioc::get::<Prices>().of("tea", 2), 20);
```

> [!NOTE]
> A test can replace a method that is not generic, not a `const fn`, and that does not
> return a reference. For another one, `Type::mock().method()` says why it cannot, and
> `Ioc::instance()` replaces the whole service instead. Only one `impl` of a type can have
> `#[service]`. Write the lifetime of a type that borrows, as `-> Chars<'_>`: the mock
> leaves that method alone, and a hidden one does not compile in the tests.

Calling `Type::mock().method()` again starts over: the answers and the calls of the old mock
are forgotten, and its handle stops counting. Keep the first handle to give the method more
answers.

### Answering One Call

`on_call()` answers only one call, counted from 1. `with_args()`
answers only the calls with these arguments. Every other call gets the answer of the whole
method, or runs the method itself when it has none:

```rust
# use athenna::prelude::*;
#[service]
struct Payments;

#[service]
impl Payments {
    fn charge(&self, card: &str) -> Result<String> {
        Ok("paid".to_string())
    }
}

let charge = Payments::mock().charge();

charge.reject(Exception::new("the card was declined").status(402));
charge.on_second_call().resolve("paid on the second try".to_string());
charge.with_args("4242").resolve("paid with the test card".to_string());

let payments = Ioc::get::<Payments>();

assert!(payments.charge("1111").is_err());
assert_eq!(payments.charge("1111")?, "paid on the second try");
assert_eq!(payments.charge("4242")?, "paid with the test card");
# Ok::<(), Exception>(())
```

| Method | Answers |
| --- | --- |
| `on_call(number)` | Only that call, counted from 1 |
| `on_first_call()`, `on_second_call()`, `on_third_call()` | Only the first, the second or the third call |
| `with_args(arguments)` | Only the calls with these arguments. [`Match::any()`](#watching-the-calls) takes any value |

After `with_args()`, `on_call()` counts only the calls with those arguments:

```rust
# use athenna::prelude::*;
#[service]
struct Prices;

#[service]
impl Prices {
    fn of(&self, id: u32) -> u32 {
        id
    }
}

let coffee = Prices::mock().of().with_args(7);

coffee.on_first_call().returns(5);
coffee.on_second_call().returns(6);

let prices = Ioc::get::<Prices>();

assert_eq!(prices.of(7), 5);
assert_eq!(prices.of(1), 1);
assert_eq!(prices.of(7), 6);
```

When two answers fit a call, the one of `with_args()` with `on_call()` wins, then the one of
`on_call()`, then the newest `with_args()`, then the one of the whole method. `spy()` works
the same way: `price.on_second_call().spy()` runs the method itself on the second call, even
when the whole method has an answer.

### Watching the Calls

Each answer returns the calls of the method, so the test may check them at the end:

```rust
# use athenna::prelude::*;
#[service]
struct Mailer;

#[service]
impl Mailer {
    fn send(&self, to: &str, subject: &str) {}
}

let send = Mailer::mock().send().returns(());

Ioc::get::<Mailer>().send("ana@example.com", "Welcome");

send.assert_called_once_with("ana@example.com", "Welcome");
send.assert_not_called_with("lima@example.com", Match::any());

let to: String = send.first().arg(0);

assert_eq!(to, "ana@example.com");
```

| Method | Fails the test unless |
| --- | --- |
| `assert_called()` | The method was called |
| `assert_called_once()` | It was called once |
| `assert_called_times(times)` | It was called that many times |
| `assert_called_with(arguments)` | One call had these arguments |
| `assert_called_once_with(arguments)` | It was called once, with these arguments |
| `assert_called_times_with(times, arguments)` | It was called that many times, and one call had these arguments |
| `assert_called_with_match(arguments)` | One call had these arguments, as `assert_called_with()` |
| `assert_not_called()` | It was never called |
| `assert_not_called_with(arguments)` | No call had these arguments |
| `assert_not_called_with_match(arguments)` | No call had these arguments, as `assert_not_called_with()` |
| `assert_called_before(other)` | Its first call came before the last call of the other mock |
| `assert_called_after(other)` | Its last call came after the first call of the other mock |
| `assert_not_called_before(other)`, `assert_not_called_after(other)` | The opposite |

Each argument of an assert is compared by how `{:?}` writes it, and `Match::any()` takes
any value. So `7.0` and `7` are not the same, and a `HashMap` or a `HashSet`, whose order
changes, should be read with `arg::<T>()` and compared there. A failed assert lists every
call, with each argument as `{:?}` writes it, so you see what the method received: pass a
token as a [secret](../../common/guide/secrets.md), which is always `***`.

An `async` method counts a call when it is awaited, as its code runs.

The calls also give the arguments themselves:

| Method | Result |
| --- | --- |
| `count()` | How many times the method was called |
| `list()` | Each call, the first one first |
| `first()`, `last()` | The first or the last call. The test fails when there is none |
| `call.arg::<T>(index)` | The argument, counted from 0, with its own type |
| `call.args()` | Each argument as `{:?}` writes it |
| `call.return_value::<T>()` | What the call returned, the answer of the test or of the method itself |
| `reset_history()` | Forgets the calls so far. The answers stay |
| `restore()` | Puts the method back as it was |

`arg()` needs a type that has `Clone`, or a reference to one, as `&str` or `&Order`. The
mock keeps only the text of a type with a lifetime, as `Cow<str>` or `Option<&str>`. Write
`#[mock(text)]` before an argument to keep only its text too, as for a type whose lifetime
is not written, as `Context` for a `Context<'a>`. An argument whose type has no `Debug` is
`None` in `args()`. Two different secrets look the same, as both are `***`.

`reset_history()` also starts the count of `on_call()` again.

`return_value()` needs a type that has `Clone`, as `arg()`. In the tests, the body of each
method that a mock can replace runs inside a closure, or an `async` block, so the mock sees
what a `return` or a `?` gives. A call that panicked returned nothing.

[`Mock::restore_all()`](../../test/guide/testing.md#mocks-and-fakes) puts every method back at
once.

## Services and State

A service is shared by the whole application, so its methods receive `&self` and cannot
change its fields. That is what makes a service safe to use from many requests at once. Keep
what changes in the database or in the cache, and give the service only what it needs to
reach them.
