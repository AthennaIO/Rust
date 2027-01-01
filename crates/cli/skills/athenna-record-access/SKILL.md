---
name: athenna-record-access
description: Use when a route, a command or a tool reads, lists, changes or deletes something that belongs to a person, a team or an account. Stops one customer from seeing the data of another.
---

# Who may see this record?

A login says who the person is. It does not say that order 7 is theirs. Anybody can change the number in the address.

## Put the owner in the query

Look for the order of this person, and not for the order:

```rust
use athenna::prelude::*;

pub async fn find_order(user_id: i64, order_id: i64) -> Result<String> {
    let item = Database::raw("SELECT item FROM orders WHERE id = ? AND user_id = ?")
        .bind(order_id)
        .bind(user_id)
        .fetch_optional()
        .await?;

    match item {
        Some(row) => Ok(row.get("item")?),
        None => Err(NotFoundException::new("No such order.")),
    }
}
```

## Rules

- **Answer 404, and not 403,** when the record is of somebody else. A 403 tells that it exists.
- **The owner comes from the session or from the token.** Never from the body, the query or a header that the client writes.
- **Every query has it:** the list, the total, the export, the update, the delete and the search. The list is the one that people forget.
- **What is inside has it too.** For `/orders/:id/items/:item`, check that the item is of that order.
- **A key of the cache has the owner,** as `orders:{user_id}`.
- **A job, a command and a tool of an agent check it again.** They do not pass by the route.
- **Inside one account, people may do different things.** When the request does not say who may do it, it is a rule of the business: use the skill `athenna-human-in-the-loop`.

## Prove it

Write a test with two people: the second one asks for the record of the first, and gets 404. Do it for reading, changing and deleting.

## Read more

- `athenna guide http/middleware`
- `athenna guide http/session`
- `athenna guide http/urls#signed-urls`, for a link that works without a login
- `athenna guide storage/storage#signed-urls`, for a private file
