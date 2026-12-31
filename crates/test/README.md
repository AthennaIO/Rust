# athenna-test

> Write tests for Athenna applications: `#[athenna::test]`, asserts and mocks.

Part of the [Athenna Framework](https://athenna.io).

```rust
use athenna::prelude::*;

#[athenna::test(setup = company, timeout = 30.seconds())]
#[case("Ana")]
async fn sends_the_welcome(company: String, name: &str) {
    let send = Mailer::mock().send().returns(());
    let http = HttpClient::fake().with("api.example.com/*", json!({ "ok": true }));

    Ioc::get::<Users>().create(name, &company).await;

    send.assert_called_once_with(name, Match::any());
    http.assert_sent_count(1);
    assert_subset!(json!({ "name": name }), json!({ "name": "Ana" }));
}
```

Read the guide: [Testing](guide/testing.md).

## Installation

Put it only in `[dev-dependencies]`, so a normal build never has a mock:

```toml
[dev-dependencies]
athenna-test = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dev-dependencies]
athenna-framework = { version = "0.1", features = ["test"] }
```

Run the tests with `cargo nextest run`, which gives each test its own process.
