---
name: athenna-code-placement
description: Use before creating a file, a controller, a service, a command, a middleware or a helper, or when a controller is growing. Says where each piece of code goes in an Athenna project.
---

# Where the code goes

| The code | Goes in |
| --- | --- |
| Reads the request and chooses the answer | A controller, `src/controllers` |
| Is a rule of the business, or changes data | A service, `src/services` |
| Runs before many routes, as "who is it?" | A middleware, `src/middlewares` |
| Runs from the terminal | A command, `src/commands` |
| Connects to something when the application starts | A provider, `src/providers` |
| Reads a variable of the environment | `src/config`, and nowhere else |
| Is a text or a page for the customer | `resources/` |

When the project already has other folders, follow the project.

## A controller has three steps

Take the input, call the service, answer. The rule stays in the service, so a command and another route can use it too.

```rust
use athenna::prelude::*;

#[derive(Debug, Validate)]
pub struct NewOrder {
    #[validate(min_length(2))]
    pub item: String,
    pub quantity: u32,
}

#[derive(RouteSchema)]
pub struct StoreOrder {
    body: NewOrder,
}

#[service]
pub struct OrderService;

impl OrderService {
    pub async fn create(&self, item: &str, quantity: u32) -> Result<u64> {
        // Checks the stock and saves the order.
        Ok(u64::from(quantity) + item.len() as u64)
    }
}

#[controller]
pub struct OrderController {
    orders: Inject<OrderService>,
}

impl OrderController {
    pub async fn store(&self, ctx: Context<StoreOrder>) -> Result<Response> {
        let order = ctx.request.body();
        let id = self.orders.create(&order.item, order.quantity).await?;

        ctx.response.status(201).send(json!({ "id": id }))
    }
}
```

## When to create something new

- **A service:** when there is a rule. A route that only reads one row and answers it may do it in the controller.
- **A function:** when the part has a name and a use of its own. Not because the function is long.
- **A trait:** when two types already need it. A test does not need one: `Type::mock()` replaces a method.
- **A helper:** put it in the module of its subject, as `money.rs`. Never in `utils`, `helpers` or `common`.

## Read more

- `athenna guide http/controllers`
- `athenna guide ioc/container#creating-services`
- `athenna guide http/middleware`
- `athenna guide artisan/console`
- `athenna guide ioc/providers`
- `athenna guide config/configuration#your-own-configuration-sections`
