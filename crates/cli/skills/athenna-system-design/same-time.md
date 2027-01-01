# Two things at the same time

**The mistake:** look first, then save. Two requests look at the same moment, both see that it is free, and both save.

## Two people take the same thing

- **Do:** create a unique index, as one row for each `(room, starts_at)`, and turn its error into a 409. The database never gets it wrong.
- **When an index cannot say it,** as two times that overlap: lock the parent row with `SELECT ... FOR UPDATE` inside a transaction, then look, then save.
- **Not when:** one person changes only their own data, and the last change may win.

```rust
use athenna::prelude::*;

pub async fn book(room_id: i64, starts_at: &str) -> Result<()> {
    Database::transaction(async || {
        Database::raw("SELECT id FROM rooms WHERE id = ? FOR UPDATE")
            .bind(room_id)
            .fetch_one()
            .await?;
        Database::raw("INSERT INTO bookings (room_id, starts_at) VALUES (?, ?::timestamptz)")
            .bind(room_id)
            .bind(starts_at)
            .execute()
            .await?;

        Ok::<(), Exception>(())
    })
    .attempts(3)
    .await
}
```

## The last item is sold twice

- **Do:** change and check in one command: `UPDATE products SET stock = stock - 1 WHERE id = ? AND stock > 0`. When it changes no row, there is none left.

## The same event or click arrives twice

- **Do:** save the id of the event in a table with a unique index, in the same transaction as its effect. The second one fails and is ignored.
- **For a button:** the client sends a key that it creates once for each order, and the server keeps it in the same way.
- **`Cache::add` is enough** only when a repeat is a waste and not a loss.

## Two people edit the same form

- **Do:** keep a column `version`, and save with `WHERE id = ? AND version = ?`. When it changes no row, somebody saved before: answer 409.

## It changes during a slow call

- **Do:** read the row again after the call and before you act. Never keep a transaction open during a call to another service.

## Two transactions wait for each other

- **Do:** lock the rows always in the same order, and use `.attempts(3)`.

## Read more

- `athenna guide database/database#database-transactions`
- `athenna guide database/database#handling-deadlocks`
- `athenna guide cache/cache#atomic-locks`
