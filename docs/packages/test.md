# test

> Write tests for applications: `#[athenna::test]`, asserts and mocks.

- Crate: `athenna-test`, with its macros in `athenna-test-macros`
- Candidates in Rust: the test support of Rust, nextest, pretty_assertions, regex
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [Testing](../../crates/test/guide/testing.md)

## Decisions

Approved on 2026-12-24.

- The tests run with `#[test]` and nextest. `#[athenna::test]` may be `async` and return a `Result`, sets `APP_ENV=test`, reads `.env.test`, and gives the test an `assert_eq!` that shows a diff.
- The hooks are options: `setup = function` runs before the test, and the test receives what it returns. There is no hook after a test, because each process of nextest starts with clean mocks and configuration.
- `timeout = duration` sets a timeout. A test with a timeout runs in a thread of its own, so it fails even when it blocks without `.await`. There is no default timeout.
- `#[case(...)]` runs the test once for each case. A test is skipped with `#[ignore]`, expected to fail with `#[should_panic]`, grouped with a module and the filter of nextest, and tried again with `retries` in the config of nextest. `cargo nextest run name` runs one test, and `Drop` cleans up.
- Besides the asserts of Rust, there are macros: `assert_subset!`, `assert_match!`, `assert_close!`, `assert_same_members!`, `assert_include_members!`, each with its `not`.
- A method of a service is mocked with `Service::mock().method()`, written by `#[service]` in `ioc`, with the asserts of the calls as its methods: `assert_called_once_with(7)`. A request of the HTTP client is faked with `HttpClient::fake()` in `common`. `Mock::restore_all()` undoes every mock, and `Match::any()` matches any argument.
- `call.return_value::<T>()` gives what a call returned: in the tests, the body of a method that a mock can replace runs inside a closure, or an `async` block, so the mock keeps what it returned. Asked for on 2026-12-24.
- Each package has its own fake, when it is written.
- `test` turns on the `testing` of `ioc` and of `common`, and replaces the feature `testing` of `athenna`. It is not in `full`, so `full` never brings a mock.

## Waits for other packages

- Sending a request to the application, and the asserts of its response: `http`.
- Hooks before and after all the tests of a file, and a clean database per test: `database`.
- The commands of the console in a test: `artisan` (done: `TestCommand`).
- The application in a test: `core` (done on 2026-12-30: `#[athenna::test(http)]`, also `console`, `cron` and `worker`, boots the application before the setup and shuts it down after the test, even when it fails; a test of `tests/` keeps the `src/lib.rs` of the package in its program).
- The fakes of `Queue`, `Mail`, `Event` and `Storage`: each package.
- A clock, with `now()`, to set the time of now in a test: when a package needs it.

## Security

- A mock or a fake exists only in test builds: the hooks are written only with the feature `testing`, which only `athenna-test` turns on.
- A failed assert of the HTTP fake shows only the method and the URL without its query, never the headers or the body.

## Performance and memory

- nextest runs each test in its own process, in parallel.
- Without `testing`, a method of a service and a request of the HTTP client are exactly the code that was written.
