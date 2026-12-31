```rust
use athenna::prelude::*;

#[controller]
pub struct OrderController;

impl OrderController {
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!([{ "id": 1 }]))
    }

    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?;

        ctx.response.send(json!({ "id": id }))
    }
}

Route::get("/orders", OrderController::index);
Route::get("/orders/:id", OrderController::show);
```
