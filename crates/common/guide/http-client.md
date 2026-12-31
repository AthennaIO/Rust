# HTTP Client

> **TL;DR** Call other services with `HttpClient`, which speaks JSON, follows redirects
> and tries again when the network fails. In a test, `HttpClient::fake()` answers without
> sending anything.

- [Introduction](#introduction)
- [Making Requests](#making-requests)
    - [Responses](#responses)
    - [Request Data](#request-data)
    - [Attaching Files](#attaching-files)
    - [Headers](#headers)
    - [Query Parameters](#query-parameters)
    - [Authentication](#authentication)
    - [Base URLs and Reusable Requests](#base-urls-and-reusable-requests)
    - [Conditional Options](#conditional-options)
    - [Timeouts](#timeouts)
    - [Retries](#retries)
    - [Redirects](#redirects)
    - [Error Handling](#error-handling)
- [Concurrent Requests](#concurrent-requests)
- [Streaming Responses](#streaming-responses)
    - [Downloading Files](#downloading-files)
- [Configuring the Client](#configuring-the-client)
    - [Cookies](#cookies)
    - [TLS Certificates](#tls-certificates)
    - [Hooks](#hooks)
- [Testing](#testing)
    - [Faking Responses](#faking-responses)
    - [Faking Response Sequences](#faking-response-sequences)
    - [Fake Callback](#fake-callback)
    - [Inspecting Requests](#inspecting-requests)
- [Building URLs](#building-urls)
- [Matching Routes](#matching-routes)

## Introduction

Athenna has a small HTTP client to talk to other services, such as the API of a payment
provider. It sends JSON, reads JSON, follows redirects and tries again when the network
fails.

The client lives behind the feature `http-client`, so turn it on in your `Cargo.toml`:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["http-client"] }
```

## Making Requests

You may send a request with the methods of `HttpClient`, named after the HTTP methods:

```rust no_run
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::get("https://api.example.com/users/1").await?;
let user: Value = response.json()?;

println!("{}", user["name"]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | What it sends |
| --- | --- |
| `HttpClient::get(url)` | A `GET` |
| `HttpClient::post(url)` | A `POST` |
| `HttpClient::put(url)` | A `PUT` |
| `HttpClient::patch(url)` | A `PATCH` |
| `HttpClient::delete(url)` | A `DELETE` |
| `HttpClient::head(url)` | A `HEAD`, which receives only the status and the headers |
| `HttpClient::download(url, path)` | A `GET`, saved to a file. See [Downloading Files](#downloading-files) |

To send a body, a header or any other option, write it after the method. The request is
only sent by `.await`:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::post("https://api.example.com/users")
    .header("authorization", "Bearer token")
    .body(json!({ "name": "Ana" }))
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

When some options are the same for many requests, start with `HttpClient::builder()`, keep
the builder, and send each request with its methods, which take the URL. The builder is
cheap to clone:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let api = HttpClient::builder()
    .prefix_url("https://api.example.com")
    .header("authorization", "Bearer token");

let users = api.clone().get("users").await?;
let created = api.post("users").await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

For another method, such as `OPTIONS`, choose it with `method()` and the URL with `url()`,
and send the request with `request()`:

```rust no_run
# use athenna::prelude::*;
use athenna::common::Method;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .method(Method::OPTIONS)
    .url("https://api.example.com/users")
    .request()
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Responses

A request gives a `ClientResponse`, with the whole body. You may read the body in a few
ways:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::get("https://api.example.com/users/1").await?;

let user: Value = response.json()?;
let text: String = response.text();
let bytes: &[u8] = response.bytes();
let kind: Option<&str> = response.header("Content-Type");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | Result |
| --- | --- |
| `json::<T>()` | The body as JSON, in any type that serde reads, such as a struct of yours with `#[derive(Deserialize)]`. A body that is not JSON of that type is an error |
| `text()` | The body as a text. Bytes that are not valid UTF-8 become `�` |
| `bytes()` | The bytes of the body |
| `into_bytes()` | The bytes of the body, taken without a copy |
| `header(name)` | A header, with its name in any case |

The response also has these fields:

| Field | What it has |
| --- | --- |
| `status_code` | The status, such as `200` |
| `ok` | If the status is from 200 to 299, or 304 |
| `headers` | The headers, with their names in lowercase. A header that comes more than once has its values joined by `, ` |
| `url` | The URL that answered, after the redirects |
| `request_url` | The URL of the request, before the redirects |
| `redirect_urls` | The URL of each redirect, in order |
| `retry_count` | How many times the request was tried again |
| `timings` | How long it took: `first_byte`, until the headers arrived, `download`, to receive the body, and `total` |

The `timings` are written in milliseconds in JSON. When you print a response with `{:?}`,
it shows the size of the body, never the body itself, and the URL without its query,
which may have a secret.

### Request Data

`body()` chooses what the request sends. It accepts JSON, a text, bytes, or a form:

| Value | Sent as |
| --- | --- |
| `json!({ "name": "Ana" })` | JSON, with `content-type: application/json` |
| `"Ana"` or a `String` | The text, as it is |
| `Vec<u8>` or `&[u8]` | The bytes, as they are |
| `FormData` | A form, as `multipart/form-data`. See [Attaching Files](#attaching-files) |

`input()` sets one key of the JSON, so you may build it key by key:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
// Sends {"name":"Ana","age":30}
let response = HttpClient::builder()
    .input("name", "Ana")
    .input("age", 30)
    .post("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A body that is not a JSON object is replaced by one at the first `input()`. A `body()`
after `input()` replaces the whole body.

The values of `body()` become a `Body`, an enum with the variants `Json`, `Text`, `Bytes`
and `Form`. You only name it when you read the body of a request in a
[hook](#hooks):

```rust
# use athenna::prelude::*;
use athenna::common::Body;

assert_eq!(Body::from(json!({ "name": "Ana" })), Body::Json(json!({ "name": "Ana" })));
assert_eq!(Body::from("Ana"), Body::Text("Ana".to_string()));
assert_eq!(Body::from(vec![1, 2, 3]), Body::Bytes(vec![1, 2, 3]));
```

When you print a `Body` with `{:?}`, its bytes and its files are written by their size,
never by their content.

### Attaching Files

`FormData` is a form with texts and files, as the `FormData` of JavaScript. `append()`
adds a text, and `append_file()` adds a file, with its content and its name. The type of
the file comes from the extension of its name:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let avatar = File::new(Path::storage("avatar.png")).get_content().await?;

let form = FormData::new()
    .append("name", "Ana")
    .append_file("avatar", avatar, "avatar.png");

let response = HttpClient::builder()
    .body(form)
    .post("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Headers

`header()` sets one header, and `headers()` sets all of them, removing the ones set
before. The names are kept in lowercase:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .headers([("accept", "text/html"), ("x-request-id", "1")])
    .header("X-Tenant", "example")
    .get("https://example.com")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | What it does |
| --- | --- |
| `header(name, value)` | Sets a header |
| `headers([(name, value)])` | Sets all the headers, removing the ones set before |
| `safe_header(name, value)` | Sets a header only when it is not set yet |
| `remove_header(name)` | Removes a header |

Every request sends `user-agent: athenna/<version>` and `accept: application/json`, unless
you set another value. Only a [stream](#streaming-responses) and a
[download](#downloading-files) send `accept: */*` instead. A JSON body sends
`content-type: application/json`, unless you set another one too.

### Query Parameters

`query()` sets a value of the query of the URL. The values are encoded for you:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
// Sends to https://api.example.com/users?page=2&name=Ana+Lima
let response = HttpClient::builder()
    .query("page", 2)
    .query("name", "Ana Lima")
    .get("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | What it does |
| --- | --- |
| `query(name, value)` | Sets a value of the query |
| `search_params([(name, value)])` | Sets the whole query, removing the values set before |
| `safe_query(name, value)` | Sets a value only when it is not set yet |
| `remove_query(name)` | Removes a value of the query |

When the builder has a query, it replaces the whole query of the URL. A URL such as
`/users?page=1` keeps its own query only when the builder has none.

### Authentication

`username()` and `password()` send the basic authentication. For a token, set the header
`authorization` yourself:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let basic = HttpClient::builder()
    .username("ana")
    .password("secret")
    .get("https://api.example.com/me")
    .await?;

let token = Secret::new("my-token".to_string());
let bearer = HttpClient::builder()
    .header("authorization", format!("Bearer {}", token.expose()))
    .get("https://api.example.com/me")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

When a request has the header `authorization`, the basic authentication is not sent. Keep
your tokens in a `Secret`, so they don't reach a log by mistake. See [Secrets](secrets.md).

### Base URLs and Reusable Requests

`prefix_url()` is the start of every URL, such as the address of an API. The URL of each
request comes after it, with one `/` between them. The builder may be cloned, so you may
keep its options and send many requests with them:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let api = HttpClient::builder()
    .prefix_url("https://api.example.com/v1")
    .header("authorization", "Bearer token");

// Sends to https://api.example.com/v1/users
let users = api.clone().get("/users").await?;
let created = api.input("name", "Ana").post("/users").await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

With a prefix, give each request only its path: a whole URL would come after the prefix
too. `url()` sets the URL without sending the request. Then an empty URL, such as
`get("")`, uses it. To use the same options in every request of your application, see
[Configuring the Client](#configuring-the-client).

### Conditional Options

`when()` changes the builder only when a condition is true, and `when_some()` only when an
`Option` has a value, with the value:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let debug = true;
let tenant: Option<&str> = Some("example");

let response = HttpClient::builder()
    .when(debug, |builder| builder.header("x-debug", "1"))
    .when_some(tenant, |builder, tenant| builder.header("x-tenant", tenant))
    .get("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Timeouts

A request has three limits of time:

| Method | The most time | Default |
| --- | --- | --- |
| `timeout(time)` | For each request, with its body. Each redirect and each try starts it again | None |
| `connect_timeout(time)` | To connect to the server | 30 seconds |
| `read_timeout(time)` | Without receiving data, also while the server prepares the answer | 30 seconds, but only without `timeout()` |

With `timeout()`, the default `read_timeout()` is off, so a slow API may take its time to
answer. Add `read_timeout()` too, to also limit the silence of the server:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .timeout(2.minutes())
    .read_timeout(30.seconds())
    .connect_timeout(5.seconds())
    .get("https://api.example.com/reports")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A request that takes too long fails with the code `ETIMEDOUT`. See
[Error Handling](#error-handling).

### Retries

The client tries a request again when the network fails, such as with `ECONNREFUSED` or
`ETIMEDOUT`, or when the server answers with one of these statuses: 408, 413, 429, 500,
502, 503, 504, 521, 522 or 524. It tries 2 more times, and waits 1 second, then 2
seconds, with a few random milliseconds. When the server sends the header `retry-after`,
the client waits that time instead. When that time is longer than the `timeout()`, the
request is not tried again at all. A 413 is only tried again with `retry-after`.

By default, only `GET`, `PUT`, `HEAD`, `DELETE`, `OPTIONS` and `TRACE` are tried again,
not a `POST` or a `PATCH`. `retry()` changes how many more times to try, and `retry(0)`
turns it off:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .retry(5)
    .get("https://api.example.com/users")
    .await?;

println!("tried again {} times", response.retry_count);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`retry_strategy()` chooses the time until the next try. It receives the error, the
number of the try, starting at 1, and a `RetryObject`, with `computed_delay`, the time
that the rules above chose, and `retry_after`, the time that the server asked for.
`computed_delay` is zero when the rules would not try again, and a zero from your
strategy stops the tries:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .retry(5)
    .retry_strategy(|_error, count, retry| match retry.computed_delay.is_zero() {
        true => Duration::ZERO,
        false => Duration::from_millis(200 * u64::from(count)),
    })
    .get("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

> [!WARNING]
> Retrying resends the same HTTP request. Only retry idempotent operations, which give
> the same result when they run twice. A strategy that ignores a zero `computed_delay`
> also tries a `POST` again, and may create a payment twice. It also passes the limit of
> `retry()`, so it must stop by itself.

An error status is tried again even with `throw_http_errors(false)`. A
[stream](#streaming-responses) and a [download](#downloading-files) are never tried
again.

### Redirects

The client follows the redirects of the server, up to 10 times. After that, the request
fails with the code `ERR_TOO_MANY_REDIRECTS`:

| Method | What it does |
| --- | --- |
| `follow_redirect(false)` | Does not follow the redirects. Then a status from 300 to 399 is `ok` too |
| `follow_redirects(false)` | The same as `follow_redirect()` |
| `max_redirects(amount)` | The most redirects to follow. 10 by default |
| `method_rewriting(true)` | Sends a `GET` without the body after a redirect such as 301 or 302. By default, only a 303 does it |

A redirect to another site, or from `https` to `http`, does not receive the headers
`authorization`, `cookie` and `host`, nor the basic authentication. The other headers,
such as `x-api-key`, still go to the other site, so only send a key to a server that
redirects to places you trust.

### Error Handling

A status that is not `ok`, such as 404 or 500, is an error, `CommonError::HttpStatus`, with
the whole answer inside it. When the server cannot be reached, or the answer does not
arrive whole, the error is `CommonError::HttpRequest`, with the name of
the failure in `code`, such as `ETIMEDOUT`, `ECONNREFUSED` or `ENOTFOUND`:

```rust no_run
# use athenna::prelude::*;
use athenna::common::CommonError;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
match HttpClient::get("https://api.example.com/users/1").await {
    Ok(response) => println!("{}", response.text()),
    Err(CommonError::HttpStatus { status: 404, .. }) => println!("the user does not exist"),
    Err(CommonError::HttpRequest { code, .. }) if code == "ETIMEDOUT" => println!("too slow"),
    Err(error) => return Err(error.into()),
}
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The message of the error has the method and the URL, without its query and its password,
which may have secrets. With `?`, it becomes an `Exception` with the status 500: a 404 of
another service is a failure of your application, not a missing page. See
[Error Handling](errors.md).

When an error status is a normal answer, call `throw_http_errors(false)`. The response
comes back, and you check `ok`:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .throw_http_errors(false)
    .get("https://api.example.com/users/1")
    .await?;

if !response.ok {
    println!("the API answered {}", response.status_code);
}
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Concurrent Requests

Requests are normal `async` operations, so you may send many of them at the same time with
`concurrently()`, and limit how many go at once with `concurrently_with_limit()`. See
[Concurrency](concurrency.md):

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let users = vec![1, 2, 3]
    .concurrently_with_limit(10, async |id| {
        let url = format!("https://api.example.com/users/{id}");
        let user: Value = HttpClient::get(url).await?.json()?;

        Ok(user)
    })
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Streaming Responses

`stream()` sends the request and gives you the body as it arrives, so a large answer
never stays whole in memory. The `ClientStream` has the fields `status_code`, `ok`,
`headers`, `url`, `request_url` and `redirect_urls`, and the method `header()`. You read
its body as the stream of a file:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let mut stream = HttpClient::builder()
    .url("https://example.com/videos/intro.mp4")
    .stream()
    .await?;

let mut chunk = vec![0; 64 * 1024];
let mut size = 0;

loop {
    let read = stream.read(&mut chunk).await?;

    if read == 0 {
        break;
    }

    size += read;
}
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A stream is never tried again, and the hooks of `after_response()` do not run for it. It
does not send `accept: application/json`, because a stream is usually a file.

### Downloading Files

`download()` saves the body of a `GET` to a path, and gives you the `File`. It creates the
folders of the path, and the file is only replaced when the download finishes, so a
failure never leaves half a file in the path:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let file = HttpClient::download("https://example.com/report.pdf", Path::storage("report.pdf"))
    .await?;

let private = HttpClient::get("https://example.com/invoices/1.pdf")
    .header("authorization", "Bearer token")
    .download(Path::storage("invoices/1.pdf"))
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A status that is not `ok` is always an error here, even with `throw_http_errors(false)`.

## Configuring the Client

`HttpClient::builder()` and the methods of `HttpClient` start from a default builder.
`HttpClient::set_builder()` changes it, as to send a header in every request of your
application. Call it when your application starts:

```rust no_run
# use athenna::prelude::*;
HttpClient::set_builder(HttpClientBuilder::new().header("user-agent", "my-app/1.0"));
```

`HttpClientBuilder::new()` gives a builder without the options of `set_builder()`. These
options choose how the client connects:

| Method | What it does |
| --- | --- |
| `decompress(false)` | Receives the body as the server sent it, without asking for a compressed one. It is decompressed by default |
| `http2(true)` | Uses HTTP/2 when the server accepts it. Only HTTP/1.1 is used by default |
| `local_address(address)` | The address of this machine to send from, when it has more than one |
| `cookie_jar(jar)` | Keeps the cookies of the servers. See [Cookies](#cookies) |
| `reject_unauthorized(false)`, `certificate_authority(pem)`, `certificate(pem)`, `key(pem)` | The options of TLS. See [TLS Certificates](#tls-certificates) |

Requests with the same options share a pool of connections, so you don't need to keep a
client yourself.

### Cookies

A `CookieJar` keeps the cookies that servers send, and sends them back, as a browser does.
You may give a clone of the same jar to many builders, so they share the cookies:

```rust
# use athenna::prelude::*;
use athenna::common::CookieJar;

let jar = CookieJar::new();
let builder = HttpClient::builder().cookie_jar(jar.clone());

jar.add("session=abc; Path=/", "https://example.com");

assert_eq!(jar.cookies("https://example.com").as_deref(), Some("session=abc"));
assert_eq!(jar.cookies("https://other.example.com"), None);
```

`add()` receives a cookie as a server would send it, and the URL that sent it. `cookies()`
gives the cookies that a request to a URL sends, in the header `cookie`.

### TLS Certificates

You may give the options of TLS for a server with its own certificates:

| Method | What it does |
| --- | --- |
| `reject_unauthorized(false)` | Accepts a server whose certificate is not valid. Only do it in tests |
| `certificate_authority(pem)` | Trusts the authorities of these certificates, in PEM, instead of the ones of the system |
| `certificate(pem)` | The certificate of your application, in PEM, for a server that asks for one |
| `key(pem)` | The private key of that certificate, in PEM. It is kept in a `Secret` |

You may read them from files:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .certificate_authority(File::new("certs/ca.pem").get_content().await?)
    .certificate(File::new("certs/client.pem").get_content().await?)
    .key(File::new("certs/client.key").get_content().await?)
    .get("https://internal.example.com/health")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The certificate and its key must be given together.

> [!WARNING]
> Only turn `reject_unauthorized` off in tests. Without it, anyone in the middle of the
> connection may read and change your requests.

### Hooks

Hooks run your code at moments of a request, as to write it in a log:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let response = HttpClient::builder()
    .before_request(|request| {
        println!("{} {}", request.method, request.url);
        request.headers.insert("x-request-id".to_string(), Str::uuid().to_string());
    })
    .after_response(|response| println!("{} {}", response.status_code, response.url))
    .get("https://api.example.com/users")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | When it runs |
| --- | --- |
| `before_request(\|request\| ...)` | Before each request is sent, also for each redirect and each try. It may change the request |
| `before_redirect(\|request, response\| ...)` | Before a redirect is followed. It receives the next request, which it may change, and the answer that asked for the redirect |
| `before_retry(\|error, count\| ...)` | Before a request is tried again, with the error and the number of the try |
| `before_error(\|error\| error)` | Before an error is returned. It returns the error, and may change it. It does not run for a status with `throw_http_errors(false)`, nor for options that are not valid, such as the URL |
| `after_response(\|response\| ...)` | With the answer of each try, after the redirects, before an error status becomes an error |

The request of `before_request()` and `before_redirect()` is a `ClientRequest`, with the
fields `method`, `url`, with the query, `headers`, with their names in lowercase, and
`body`. The basic authentication is added after the hooks, so they never see the
password.

## Testing

In your tests, `HttpClient::fake()` answers the requests without sending them. It exists
only with the feature `test`, which goes in `[dev-dependencies]`:

```toml
[dev-dependencies]
athenna-framework = { version = "0.1", features = ["http-client", "test"] }
```

### Faking Responses

`with()` takes a pattern of the URL and the answer. The pattern matches anywhere in the URL,
and a `*` takes any text. So `api.example.com` matches every request to that host, and
`api.example.com/users/*` only the ones to a user:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
HttpClient::fake()
    .with("api.example.com/users/*", json!({ "name": "Ana" }))
    .with("api.example.com/health", "OK")
    .with("api.example.com/posts", 503);

let user: Value = HttpClient::get("https://api.example.com/users/1").await?.json()?;

assert_eq!(user["name"], "Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A request that matches no pattern goes to the network as always. When two patterns match,
the first one answers. The answer may be:

| Answer | What the request receives |
| --- | --- |
| `json!(...)` | Status 200, with the JSON and `content-type: application/json` |
| `"text"` | Status 200, with the text |
| `503` | The status, with no body |
| `HttpClient::response()` | The status, the headers and the body you choose |
| `HttpClient::sequence()` | One answer for each request, in order |
| `HttpClient::failed_connection()` | An error of the network, as if the server were down |
| `\|request\| ...` | What the function returns, from the [request](#hooks) |

A status from 400 to 599 is an [error](#error-handling), as a real one would be. Use
`HttpClient::response()` for the headers or the body of an answer:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
HttpClient::fake().with(
    "api.example.com/payments",
    HttpClient::response()
        .status(402)
        .header("x-request-id", "abc")
        .json(json!({ "error": "card_declined" })),
);

let error = HttpClient::post("https://api.example.com/payments").await.unwrap_err();

assert!(matches!(error, athenna::common::CommonError::HttpStatus { status: 402, .. }));
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | What it sets |
| --- | --- |
| `status(code)` | The status, 200 by default |
| `header(name, value)` | One header |
| `json(value)` | The body as JSON, with its `content-type` |
| `body(bytes)` | The body as it is |

### Faking Response Sequences

`HttpClient::sequence()` answers each request with the next answer. When it ends, the
connection fails, unless `when_empty()` gives the answer for the rest:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
HttpClient::fake().with(
    "api.example.com/jobs/1",
    HttpClient::sequence()
        .push(json!({ "status": "running" }))
        .push(json!({ "status": "running" }))
        .when_empty(json!({ "status": "done" })),
);

let job: Value = HttpClient::get("https://api.example.com/jobs/1").await?.json()?;

assert_eq!(job["status"], "running");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Fake Callback

A function receives the request, and returns any of the answers above:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::common::ClientRequest;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
HttpClient::fake().with("api.example.com/*", |request: &ClientRequest| {
    match request.headers.contains_key("authorization") {
        true => 200,
        false => 401,
    }
});

let response = HttpClient::builder()
    .header("authorization", "Bearer token")
    .get("https://api.example.com/users")
    .await?;

assert_eq!(response.status_code, 200);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The fake answers where the request would be sent, so the [hooks](#hooks) and the
[retries](#retries) work as always. A failed connection, or a status such as 503 on a `GET`,
is tried again after the same wait as a real one, which adds seconds to the test. Use
`retry(0)` in the test when the tries do not matter.

The function and `sent()` receive the request as the hooks see it: the basic authentication
and the `content-type` of a JSON body are added after them, so they are not there.

### Inspecting Requests

`HttpClient::fake()` returns the fake, which keeps every request sent while it is on, also
the ones that went to the network:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::common::Method;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let http = HttpClient::fake().with("api.example.com/*", 201);

HttpClient::builder()
    .body(json!({ "name": "Ana" }))
    .post("https://api.example.com/users")
    .await?;

http.assert_sent(|request| request.method == Method::POST && request.url.ends_with("/users"));
http.assert_not_sent(|request| request.url.contains("/posts"));
http.assert_sent_count(1);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Method | What it does |
| --- | --- |
| `assert_sent(\|request\| ...)` | Fails the test unless one request matches |
| `assert_not_sent(\|request\| ...)` | Fails the test if one request matches |
| `assert_sent_count(count)` | Fails the test unless that many requests were sent |
| `assert_nothing_sent()` | Fails the test if a request was sent |
| `sent()` | Each request, the first one first |
| `restore()` | Turns the fake off |

A failed assert lists the method and the URL of each request, without the query, the
headers or the body, so the tokens they carry never reach the output of the tests. The path
of the URL is shown.
[`Mock::restore_all()`](../../test/guide/testing.md#mocks-and-fakes) turns the fake off with
every other mock.

## Building URLs

`Url` joins and takes apart the URLs of files and APIs, such as the address of an avatar in
a CDN. `Url::join()` joins a base with a path, with one `/` between them, and encodes the
path:

```rust
# use athenna::prelude::*;
let url = Url::join("https://cdn.example.com/", "/avatars/user 1.png");

assert_eq!(url, "https://cdn.example.com/avatars/user%201.png");
```

`Url::path_from_base()` does the opposite. It gives the decoded path of a URL inside a
base, without its query, or `None` when the URL is not inside the base:

```rust
# use athenna::prelude::*;
let base = "https://cdn.example.com/files";

assert_eq!(
    Url::path_from_base("https://cdn.example.com/files/user%201.png?w=200", base),
    Some("user 1.png".to_string())
);
assert_eq!(Url::path_from_base("https://other.example.com/files/a.png", base), None);
```

The other methods work with each part of a path:

```rust
# use athenna::prelude::*;
assert!(Url::can_parse("https://example.com/docs"));
assert!(!Url::can_parse("docs/storage"));

assert_eq!(Url::normalize_path("/avatars/user.png"), "avatars/user.png");
assert_eq!(Url::encode_path("avatars/user 1.png"), "avatars/user%201.png");
assert_eq!(Url::decode_path("avatars/user%201.png"), "avatars/user 1.png");
assert_eq!(Url::decode_path("user%zz.png"), "user%zz.png");
```

| Method | Result |
| --- | --- |
| `Url::join(base, path)` | The base and the path, with one `/` between them, and the path encoded |
| `Url::path_from_base(url, base)` | The decoded path of the URL inside the base, or `None` |
| `Url::can_parse(value)` | If the value is a whole URL, with its protocol |
| `Url::normalize_path(path)` | The path without the slashes at its start |
| `Url::encode_path(path)` | Each part of the path encoded, keeping the `/` between them |
| `Url::decode_path(path)` | The path decoded. A path that is not valid stays as it is |

## Matching Routes

`Route` reads the parts of a route such as `/users/:id?page=1`. `Route::get_params_value()`
gives the values of the `:params`, read from a path with the same parts:

```rust
# use athenna::prelude::*;
use athenna::common::Route;

let params = Route::get_params_value("/users/:id/posts/:post", "/users/1/posts/2")?;

assert_eq!(params["id"], "1");
assert_eq!(params["post"], "2");
assert!(Route::get_params_value("/users/:id", "/users").is_err());
# Ok::<(), Exception>(())
```

A path with another number of parts is an error, `CommonError::RouteMatch`. The parts
without a `:` are not compared. The other methods read the names and the query:

```rust
# use athenna::prelude::*;
use athenna::common::Route;

let route = "/users/:id?page=1&name=Ana+Lima";

assert_eq!(Route::get_params_name(route), ["id"]);
assert_eq!(Route::get_query_string(route), Some("?page=1&name=Ana+Lima"));
assert_eq!(Route::remove_query_params(route), "/users/:id");
assert_eq!(Route::get_query_params_name(route), ["page", "name"]);
assert_eq!(Route::get_query_params_value(route)["name"], "Ana Lima");
```

| Method | Result |
| --- | --- |
| `Route::get_params_value(route, path)` | The values of the `:params`, by name |
| `Route::get_params_name(route)` | The names of the `:params` |
| `Route::get_query_string(route)` | The query, with its `?`, or `None` |
| `Route::remove_query_params(route)` | The route without its query |
| `Route::get_query_params_name(route)` | The names of the query |
| `Route::get_query_params_value(route)` | The values of the query, by name |
| `Route::create_matcher(route)` | A `RouteMatcher`, which checks if a path is of the route |

`Route::create_matcher()` gives a `RouteMatcher`. Its `is_match()` checks if a path is of
the route. Each `:param` takes ASCII letters, numbers, `_` and `-`, and the other parts
must be the same:

```rust
# use athenna::prelude::*;
use athenna::common::Route;

let matcher = Route::create_matcher("/users/:id");

assert!(matcher.is_match("/users/1"));
assert!(matcher.is_match("/users/ana-lima"));
assert!(!matcher.is_match("/users/1/posts"));
assert!(!matcher.is_match("/users/ana.lima"));
```
