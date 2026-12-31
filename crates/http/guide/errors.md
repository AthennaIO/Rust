# HTTP Errors

> **TL;DR** Return an error from any method and Athenna answers with its status and a JSON
> body. The details of a failure of the server go to the log and stay out of the answer.
> Implement `ExceptionHandler` to answer in your own way.

- [Introduction](#introduction)
- [HTTP Exceptions](#http-exceptions)
    - [Any Other Status](#any-other-status)
- [The Error Response](#the-error-response)
    - [Debug Mode](#debug-mode)
    - [Errors That Athenna Answers](#errors-that-athenna-answers)
- [Validation Errors](#validation-errors)
- [Logging Errors](#logging-errors)
- [Your Own Exception Handler](#your-own-exception-handler)
    - [Falling Back to Athenna](#falling-back-to-athenna)
    - [The Error Context](#the-error-context)

## Introduction

When a method, a middleware or an interceptor returns an error, Athenna turns it into the
answer of the request, through the exception handler. Any error that `?` converts to an
`Exception` works, so your methods simply return their errors. This page covers what the
client receives; [Error Handling](../../common/guide/errors.md) covers errors in general,
as defining your own.

## HTTP Exceptions

For the errors that are meant for the client, Athenna has an exception for each status.
Each `new()` gives an `Exception` with its status and its code, so you may return it from
any method:

```rust standalone_crate
use athenna::prelude::*;

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::get("/orders/:id", async |ctx: Context| {
    let id: u64 = ctx.request.param("id")?;

    if id != 7 {
        return Err(NotFoundException::new("The order was not found."));
    }

    ctx.response.send(json!({ "id": id }))
});

TestRequest::new()
    .get("/orders/8")
    .await
    .assert_status_code(404)
    .assert_body_deep_equal(json!({
        "status": 404,
        "code": "E_NOT_FOUND_ERROR",
        "name": "NotFoundException",
        "message": "The order was not found.",
    }));
# }
```

| Exception | Status | Code |
| --- | --- | --- |
| `BadRequestException` | 400 | `E_BAD_REQUEST_ERROR` |
| `UnauthorizedException` | 401 | `E_UNAUTHORIZED_ERROR` |
| `ForbiddenException` | 403 | `E_FORBIDDEN_ERROR` |
| `NotFoundException` | 404 | `E_NOT_FOUND_ERROR` |
| `MethodNotAllowedException` | 405 | `E_METHOD_NOT_ALLOWED_ERROR` |
| `NotAcceptableException` | 406 | `E_NOT_ACCEPTABLE_ERROR` |
| `RequestTimeoutException` | 408 | `E_REQUEST_TIMEOUT_ERROR` |
| `PayloadTooLargeException` | 413 | `E_PAYLOAD_TOO_LARGE_ERROR` |
| `UnprocessableEntityException` | 422 | `E_UNPROCESSABLE_ENTITY_ERROR` |
| `TooManyRequestsException` | 429 | `E_TOO_MANY_REQUESTS_ERROR` |
| `InternalServerException` | 500 | `E_INTERNAL_ERROR` |
| `NotImplementedException` | 501 | `E_NOT_IMPLEMENTED_ERROR` |
| `BadGatewayException` | 502 | `E_BAD_GATEWAY_ERROR` |
| `ServiceUnavailableException` | 503 | `E_SERVICE_UNAVAILABLE_ERROR` |
| `HttpException` | 500, or the one of `.status()` | `E_HTTP_ERROR` |

`InvalidFilterException::new(parameter, value)` is the 422 `E_INVALID_FILTER` of a filter of
the query that a route does not allow.

### Any Other Status

They are plain `Exception` values, so you may chain the methods of `Exception`, as
`.help()` and `.details()`, or change the code. `HttpException` takes any status:

```rust
# use athenna::prelude::*;
let error = HttpException::new("This time is already taken.")
    .status(409)
    .code("E_TIME_TAKEN")
    .help("Choose another time.");

assert_eq!(error.status, 409);
assert_eq!(error.name, "HttpException");
```

## The Error Response

The client receives the JSON of the error, with the status of the error:

| Field | Description |
| --- | --- |
| `status` | The status of the answer. |
| `code` | A fixed text for the problem, for the code that reads the answer. |
| `name` | The name of the error, as `NotFoundException`. |
| `message` | The text for who made the request. |
| `help` | How to solve it, when the error has a help. |
| `details` | A list of more information, when the error has any, as the problems of a validation. |

The other information of an error, of `.other_infos()`, goes to the log, never to the
client outside debug mode. The answer is JSON for every client, browsers too: for pages of
HTML, write [your own handler](#your-own-exception-handler). The only other answer is the
one of a form that failed its [validation](#validation-errors), which goes back to its
page.

The headers that a middleware or the method wrote before the error stay in the answer,
except the ones of the old body: `Content-Type`, `Content-Length`, `Content-Disposition`,
`Content-Encoding`, `Content-Range`, `ETag` and `Last-Modified`.

### Debug Mode

Outside debug mode, with `APP_DEBUG=false`, the default, an error with a status of 500 or
more is a failure of the server, and its message may tell something internal, as a query
that failed. The client receives a generic answer, with the status of the error:

```json
{
  "status": 500,
  "code": "E_INTERNAL_SERVER",
  "name": "InternalServerException",
  "message": "An internal server exception has occurred."
}
```

The HTTP exceptions are written for the client, so they keep their message at any status,
and a `ServiceUnavailableException` may tell when to come back:

```rust standalone_crate
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Config::set("app.debug", false)?;
Route::get("/reports", async |_: Context| -> Result<Response> {
    Err(Exception::new("The query of the reports failed."))
});
Route::get("/checkout", async |_: Context| -> Result<Response> {
    Err(ServiceUnavailableException::new("We are upgrading. Back in a minute."))
});

let request = TestRequest::new();

request
    .get("/reports")
    .await
    .assert_status_code(500)
    .assert_body_contains(json!({ "code": "E_INTERNAL_SERVER" }));
request
    .get("/checkout")
    .await
    .assert_status_code(503)
    .assert_body_contains(json!({ "message": "We are upgrading. Back in a minute." }));
# Ok(())
# }
```

In [debug mode](../../config/guide/configuration.md#debug-mode), with `APP_DEBUG=true`,
every answer has the whole error: its other information, its line of code, `location`, and
its causes. A panic of a method or of a middleware is a 500 too, and the server goes on.

> [!WARNING]
> Always set `APP_DEBUG` to `false` in production. Otherwise the internals of your errors
> reach your users.

### Errors That Athenna Answers

Athenna answers these errors by itself, through the same exception handler:

| Status | Code | When |
| --- | --- | --- |
| 400 | `E_BAD_REQUEST_ERROR` | The body is not valid JSON, the URL cannot be read, or the host is not [trusted](server.md#trusted-hosts). |
| 404 | `E_NOT_FOUND_ERROR` | No route has the method and the path. |
| 408 | `E_REQUEST_TIMEOUT_ERROR` | The body arrived too slowly. |
| 413 | `E_PAYLOAD_TOO_LARGE_ERROR` | The body, or the form with files, is bigger than its [limit](server.md#limits). |
| 414 | `E_URI_TOO_LONG` | A parameter of the path is longer than `http.max_param_length`. |
| 415 | `E_UNSUPPORTED_MEDIA_TYPE` | The body has a type of content that Athenna does not read. |
| 422 | `E_VALIDATION_ERROR` | The data failed its [validation](#validation-errors). |
| 429 | `E_TOO_MANY_REQUESTS_ERROR` | The client passed its [rate limit](rate-limiting.md). |
| 500 | `E_INTERNAL_SERVER` | An error that is not of HTTP, as a failed query, or a panic. |
| 503 | `E_TIMEOUT` | The middleware and the method took longer than `http.timeout`. |

## Validation Errors

A [validation](../../validator/guide/validation.md) that fails, of a `RouteSchema` or of
`T::validate()` in your method, is a 422 `E_VALIDATION_ERROR`, with a detail for each
problem: its `field`, its `message` and its `rule`:

```rust standalone_crate
# use athenna::prelude::*;
#[derive(Debug, Validate)]
struct Subscribe {
    #[validate(email)]
    email: String,
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
Route::post("/subscribers", async |ctx: Context| {
    let form = Subscribe::validate(ctx.request.body().clone()).await?;

    ctx.response.status(201).send(json!({ "email": form.email }))
});

let response = TestRequest::new()
    .post("/subscribers")
    .body(json!({ "email": "ana" }))
    .await;

response
    .assert_status_code(422)
    .assert_body_contains(json!({ "code": "E_VALIDATION_ERROR" }));
assert_eq!(response.json()["details"][0]["field"], "email");
# }
```

On a route with a session, a form of a page goes back to the page instead, with the errors
of each field and what the user typed, while a client that asks for JSON still receives the
422. See [Validation Errors and Old Input](session.md#validation-errors-and-old-input).

## Logging Errors

After it answers, the exception handler writes the error to the `exception` channel of the
[log](../../logger/guide/logging.md), with everything: its other information, its line of
code and its causes. With `LOG_PRETTY`, on by default, it writes the error as
`Exception::prettify()` shows it, one line of the log for each line.

A panic is written once, as `fatal`, by the [main function](../../core/guide/lifecycle.md#exit-codes-and-panics)
of your application, with the file and the line of your code where it happened. Its error,
with the code `E_PANIC`, still reaches the exception handler, which answers 500 without
writing it again.

You may leave out the errors that you expect, by their code or by their status:

```rust standalone_crate
# use athenna::prelude::*;
# fn main() -> Result<()> {
Config::set("http.logger.ignore_codes", ["E_NOT_FOUND_ERROR"])?;
Config::set("http.logger.ignore_statuses", [401, 403])?;
# Ok(())
# }
```

## Your Own Exception Handler

To answer errors your own way, as with pages of HTML for the browsers, implement
`ExceptionHandler` and register it with `HttpKernel::register_exception_handler()`, before
the server starts:

```rust standalone_crate
# use athenna::prelude::*;
use athenna::http::ExceptionHandler;

struct Handler;

impl ExceptionHandler for Handler {
    async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
        if ctx.error.status == 404 && !ctx.request.expects_json() {
            return ctx.response.status(404).html("<h1>This page does not exist.</h1>");
        }

        HttpExceptionHandler.handle(ctx).await
    }
}

# #[tokio::main(flavor = "current_thread")]
# async fn main() {
HttpKernel::register_exception_handler(Handler);

let request = TestRequest::new();
let page = request.get("/missing").await;

page.assert_status_code(404);
assert_eq!(page.text(), "<h1>This page does not exist.</h1>");

request
    .get("/missing")
    .header("Accept", "application/json")
    .await
    .assert_body_contains(json!({ "code": "E_NOT_FOUND_ERROR" }));
# }
```

`ctx.request.expects_json()` tells an API or a script from a browser: the `Accept` of the
request has a type of JSON, or it is a request of a script, with
`X-Requested-With: XMLHttpRequest`. `ExceptionHandler` is not in the prelude, so import it
from `athenna::http`.

A handler that fails, or panics, answers a plain 500, without anything of the error.

### Falling Back to Athenna

`HttpExceptionHandler.handle(ctx).await` answers as Athenna does, so your handler only takes
the errors that it knows, as above. It also sends a form that failed its validation back to
its page, and writes the error to the log. When your handler answers by itself, nothing is
written to the log, so write the errors that matter to you.

### The Error Context

The handler receives an `ErrorContext`, the context of the request with the error:

| Field | Description |
| --- | --- |
| `ctx.error` | The `Exception`, with its `status`, `code`, `name`, `message`, `help`, `details` and `other_infos`. |
| `ctx.request` | The request that failed. |
| `ctx.response` | The response, to write the answer. |
| `ctx.data` | The values that the middleware wrote before the error. |
| `ctx.session` | The [session](session.md), on a route with the `session` middleware. |

The exception handler runs in the task of the request, so a scope that a middleware opened
around [`ctx.next()`](middleware.md#running-around-the-method) also covers the handler of
an error of the method.
