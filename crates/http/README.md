# athenna-http

> HTTP server, routes, controllers and middlewares.

Part of the [Athenna Framework](https://athenna.io). A controller is a struct with
`#[controller]`, and each of its methods receives the context of the request, `ctx`, with
the `request`, the `response` and the `data` of the request. A route sends a path to one of
these methods, or to a closure.

```rust
use athenna_common::prelude::*;
use athenna_http::prelude::*;

#[controller]
pub struct OrderController;

#[controller]
impl OrderController {
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?; // `/orders/abc` answers 404

        if id == 0 {
            return Err(NotFoundException::new("The order was not found."));
        }

        ctx.response.send(json!({ "id": id }))
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    Route::get("/orders/:id", OrderController::show).name("orders.show");
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));

    Server::listen().port(3000).await?; // the server answers in the background

    std::future::pending::<()>().await;

    Ok(())
}
```

`Server::close().await` stops it: the server takes no new request and waits for the ones
in the middle, up to `http.shutdown_timeout`. In an application,
[athenna-core](https://crates.io/crates/athenna-core) does both, with `./app serve`, and the
feature `aws-lambda` answers the events of API Gateway and of a load balancer on AWS Lambda.

An error returned by a method becomes the answer, through `HttpExceptionHandler`: an error of
500 or more hides its message unless `APP_DEBUG` is on. `Route::resource::<OrderController>("orders")`
creates the routes of the methods `index`, `store`, `show`, `update` and `delete` that the
controller has, and the feature `testing` brings `TestRequest`, which sends requests to the
routes in a test, without a server.

## Installation

Install only this crate:

```toml
[dependencies]
athenna-http = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["http"] }
```
