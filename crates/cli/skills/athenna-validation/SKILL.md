---
name: athenna-validation
description: Use when a route, a webhook or a command receives data, or when you are about to check a value by hand. Says which check goes in the schema, in the service and in the database.
---

# Where to check each thing

| The question | Where | The answer when it fails |
| --- | --- | --- |
| Is the input well written? (size, format, type) | `RouteSchema` with `Validate` | 422, by itself |
| Do two fields agree? (the end is after the start) | A rule of the whole struct | 422, by itself |
| Does the business allow it now? (there is stock) | The service | An error of yours, as 409 |
| Can two requests break it together? (unique email) | The database, with a unique index | An error of yours, as 409 |

## Rules

- **Every route that receives a body has a `RouteSchema`.** The method then reads only the fields that the type has, so a client cannot send `role: "admin"`.
- **Do not check it again in the service.** The type already says that it is valid.
- **"Look first, then save" is not a check.** Two requests can look at the same time. Use the unique index, or a lock: see the skill `athenna-system-design`.
- **Some values never come from the body:** who the user is, the price, the account. Read them from the session or from the database.
- **A webhook is an input too.** Check its signature on the raw body, before you read it.

## Errors of the business

Give each one a name, a status and what the person can do:

```rust
use athenna::prelude::*;

#[derive(Debug, Error, Exception)]
pub enum OrderError {
    #[error("there are only {left} in stock")]
    #[exception(status = 409, help = "Choose a smaller quantity.")]
    OutOfStock { left: u32 },
}

pub fn check_stock(wanted: u32, left: u32) -> Result<()> {
    if wanted > left {
        return Err(OrderError::OutOfStock { left }.into());
    }

    Ok(())
}
```

## Read more

- `athenna guide http/requests#typed-requests`
- `athenna guide validator/validation#available-rules`
- `athenna guide validator/validation#rules-of-the-whole-struct`
- `athenna guide http/requests#validating-files`
- `athenna guide crypt/encryption#signatures-of-other-services`
- `athenna guide common/errors#defining-your-own-errors`
