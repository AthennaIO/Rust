---
name: athenna-responses
description: Use when a route answers data or an error, or when you choose a status code. Keeps private fields inside, and gives the client an answer it can act on.
---

# What a route answers

## Say what goes out

Write a type with the fields of the answer, and name it in the schema of the route. A field that the type does not have stays inside, even when somebody adds a column later.

```rust
use athenna::prelude::*;
use serde::Serialize;

/// A user, as everybody may see it.
#[derive(Serialize, Schema)]
pub struct PublicUser {
    pub id: u64,
    pub name: String,
}

#[derive(RouteSchema)]
#[response(200, body = PublicUser)]
pub struct ShowUser;

pub async fn show(ctx: Context<ShowUser>) -> Result<Response> {
    ctx.response.send(json!({ "id": 7, "name": "Ana", "password_hash": "secret" }))
}
```

The client receives only `id` and `name`.

## Choose the status

| What happened | Status |
| --- | --- |
| It worked | 200 |
| Something was created | 201 |
| It was accepted, and the work runs later | 202 |
| It worked, and there is nothing to send | 204 |
| Nobody is logged in | 401 |
| The person is known, and may not do this | 403 |
| It does not exist, or it is of somebody else | 404 |
| It is valid, but not now, as a time already taken | 409 |
| The input is wrong | 422, which `RouteSchema` gives |
| Too many requests | 429, which the rate limit gives |
| Another service that we need is down | 503 |

## Rules

- **Never answer 200 with an error inside.** Return the error, and it becomes the right status.
- **Do not blame the person for our problem.** "Your card was refused" and "the bank did not answer" are two errors.
- **Return the error with `?`.** Do not write its JSON by hand, and do not send its internal text.
- **A list always has a limit,** and says if there is more.
- **A large answer goes in parts,** as a stream.

## Read more

- `athenna guide http/responses#response-types`
- `athenna guide http/errors`
- `athenna guide common/pagination`
- `athenna guide http/responses#streamed-responses`
- `athenna guide http/openapi`
