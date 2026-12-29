# Testing

- [Introduction](#introduction)
- [Environment](#environment)
- [Writing Tests](#writing-tests)
- [Running Tests](#running-tests)
- [Preparing Each Test](#preparing-each-test)
- [Test Cases](#test-cases)
- [Timeouts](#timeouts)
- [Assertions](#assertions)
- [Mocks and Fakes](#mocks-and-fakes)

## Introduction

Rust already has a test runner and asserts, so Athenna only adds what they lack: the
`#[athenna::test]` attribute, a few asserts, and mocks for your services and the HTTP
client. Add the feature `test` to your `[dev-dependencies]` alone, so a normal build never
has a mock:

```toml
[dependencies]
athenna = { version = "0.1", features = ["http-client", "ioc"] }

[dev-dependencies]
athenna = { version = "0.1", features = ["http-client", "ioc", "test"] }
```

## Environment

Before each test, `#[athenna::test]` sets `APP_ENV` to `test` and reads the `.env.test` file
of your project, when it exists. Put there the values your tests need, such as the address
of a database for the tests. See [Configuration](../../config/guide/configuration.md#configuration-in-tests)
to change one value in a test.

## Writing Tests

Write your tests in the folder `tests` of your project, or in a module `tests` next to the
code. A test is a function with `#[athenna::test]`, which may be `async`:

```rust standalone_crate
use athenna::prelude::*;

#[athenna::test]
async fn the_api_answers() {
    let total = async { 1 + 1 }.await;

    assert_eq!(total, 2);
}
# the_api_answers();
```

An `async` test runs in a runtime of its own. A test that is not `async` runs without one, so
it may start its own runtime, or use a library that does.

A test may return a `Result`, so `?` works inside it. An error fails the test, with the
error in the output:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
async fn reads_the_port() -> Result<()> {
    let port: u16 = "3000".parse().map_err(|_| Exception::new("not a port"))?;

    assert_eq!(port, 3000);

    Ok(())
}
# reads_the_port();
```

Inside the test, `assert_eq!` and `assert_ne!` show what is different between both values,
in colors. `#[ignore]` and `#[should_panic]` work as in any test of Rust:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
#[should_panic(expected = "the card was declined")]
fn a_declined_card_stops_the_order() {
    panic!("the card was declined");
}
```

## Running Tests

Run your tests with [nextest](https://nexte.st), which gives each test its own process.
That way a mock never leaks from one test to another, and the tests run in parallel:

```shell
cargo nextest run
cargo nextest run users::             # only the tests of the module `users`
cargo nextest run the_api_answers     # only the tests with this name
```

To group tests, put them in a module, and run the module. To try a failed test again, set
`retries` in `.config/nextest.toml`:

```toml
[profile.default]
retries = 2
```

## Preparing Each Test

`setup = function` runs an `async fn` before the test. When
the test has an argument, it receives what the function returns:

```rust standalone_crate
# use athenna::prelude::*;
async fn company() -> String {
    "Lima".to_string()
}

#[athenna::test(setup = company)]
async fn shows_the_company(company: String) {
    assert_eq!(company, "Lima");
}
# shows_the_company();
```

When the function returns a `Result`, the test receives what is inside the `Ok`, and an
error fails the test. To undo something after the test, return a value
that undoes it in its `Drop`. Each test already starts with its own process, so the mocks
and the configuration need nothing.

## Test Cases

`#[case(...)]` runs the test once for each case, with the values as its arguments.
Each case is a test of its own, in a module with the name of the
test: `checks_the_ip::case_1`, `checks_the_ip::case_2` and so on:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test]
#[case("127.0.0.1", true)]
#[case("example.com", false)]
fn checks_the_ip(address: &str, valid: bool) {
    assert_eq!(Is::ip(address), valid);
}
# fn main() {
#     checks_the_ip::case_1();
#     checks_the_ip::case_2();
# }
```

With `setup`, the test receives what `setup` returns first, then the values of the case.

## Timeouts

`timeout = duration` fails a test that takes longer. A test has
no timeout by default:

```rust standalone_crate
# use athenna::prelude::*;
#[athenna::test(timeout = 30.seconds())]
async fn finishes_in_time() {
    sleep(1.milliseconds()).await;
}
# finishes_in_time();
```

A test with a timeout runs in a thread of its own, so it fails even when it blocks without
an `.await`. The time counts the `setup` too. When the time ends, the test stops there, so the
`Drop` of what it holds never runs.

## Assertions

The asserts of Rust cover most checks:

| To check that | Use |
| --- | --- |
| Two values are equal | `assert_eq!(a, b)` |
| Two values are different | `assert_ne!(a, b)` |
| A value is `true` | `assert!(value)` |
| An `Option` is empty, or has a value | `assert!(value.is_none())`, `assert!(value.is_some())` |
| A text contains another | `assert!(text.contains("Ana"))` |
| A list has a length | `assert_eq!(list.len(), 2)` |
| A value is greater than another | `assert!(a > b)` |
| A call failed with an error | `assert!(matches!(result, Err(UserError::NotFound)))` |
| An error is of a kind | `assert!(matches!(error, UserError::NotFound))` |

Athenna adds the ones Rust lacks. `assert_subset!` checks that a value contains a part of
it. Both sides become JSON, so the value may be any type with `Serialize`:

```rust
# use athenna::prelude::*;
let user = json!({ "name": "Ana", "roles": ["admin", "staff"], "address": { "city": "Lima" } });

assert_subset!(user, json!({ "name": "Ana", "roles": ["staff"] }));
assert_subset!(user, json!({ "address": { "city": "Lima" } }));
```

The others work the same way:

```rust
# use athenna::prelude::*;
assert_match!("order 1234", r"^order \d+$");
assert_close!(0.1 + 0.2, 0.3, 0.001);
assert_same_members!(vec!["Ana", "Lima"], ["Lima", "Ana"]);
assert_include_members!(vec!["Ana", "Lima", "Rio"], ["Rio"]);
```

| Macro | Fails the test unless |
| --- | --- |
| `assert_subset!(value, subset)` | Each key of the subset is in the value, with the same value. Each item of a list in the subset is in the list of the value, in any order |
| `assert_match!(text, pattern)` | The text matches the regular expression |
| `assert_close!(number, expected, delta)` | The number is within `delta` of the expected one |
| `assert_same_members!(list, expected)` | Both lists have the same items, in any order |
| `assert_include_members!(list, members)` | Each member is in the list, in any order |

Each one has its opposite, as `assert_not_subset!` and `assert_not_match!`, and each may end
with a message, as `assert!` does:

```rust
# use athenna::prelude::*;
assert_not_match!("order 1234", r"^user", "the order {} is not a user", 1234);
```

## Mocks and Fakes

A test may replace one method of a service with `Type::mock()`, and check how it was
called:

```rust standalone_crate
# use athenna::prelude::*;
#[service]
struct Mailer;

#[service]
impl Mailer {
    fn send(&self, to: &str) {}
}

#[athenna::test]
fn sends_the_welcome() {
    let send = Mailer::mock().send().returns(());

    Ioc::get::<Mailer>().send("ana@example.com");

    send.assert_called_once_with("ana@example.com");
}
# sends_the_welcome();
```

| To replace | Use | Read |
| --- | --- | --- |
| One method of a service | `Type::mock().method()` | [Replacing a Method](../../ioc/guide/container.md#replacing-a-method) |
| A whole service | `Ioc::instance(value)` | [Replacing a Whole Service](../../ioc/guide/container.md#replacing-a-whole-service) |
| The requests of the HTTP client | `HttpClient::fake()` | [Testing the HTTP Client](../../common/guide/http-client.md#testing) |

`Mock::restore_all()` turns off every mock and fake at once. A test only needs it to undo
them before it ends:

```rust standalone_crate
# use athenna::prelude::*;
# #[service]
# struct Mailer;
# #[service]
# impl Mailer {
#     fn send(&self, to: &str) -> bool {
#         true
#     }
# }
Mailer::mock().send().returns(false);
HttpClient::fake().with("api.example.com/*", 200);

Mock::restore_all();

assert!(Ioc::get::<Mailer>().send("ana@example.com"));
```
