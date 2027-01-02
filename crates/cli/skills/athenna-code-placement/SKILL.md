---
name: athenna-code-placement
description: Use before creating a file, a controller, a service, a command, a middleware or a helper, or when a controller or the whole project is growing. Says where each piece of code goes in an Athenna project, and when its folders should change.
---

# Where the code goes

## First, which layout the project has

1. **The project wrote its own rule,** in `AGENTS.md` or in its docs. Follow it.
2. **`src/domains` exists.** The layout is by subject.
3. **Neither.** The layout is by kind, or the one that the files already follow.

| The code | By kind | By subject |
| --- | --- | --- |
| Reads the request and chooses the answer | `src/http/controllers` | `src/domains/orders/http` |
| Reads the call of a tool of MCP and answers it | `src/mcp/controllers` | `src/domains/orders/mcp` |
| Is a rule of the business, or changes data | `src/services` | `src/domains/orders` |
| Is a row of the database | `src/models` | `src/domains/orders` |
| Says which address runs what | `src/routes` | `src/domains/orders/http/routes.rs` |
| Runs from the terminal | `src/console/commands` | `src/domains/orders/console` |
| Runs before the routes of one subject | `src/http/middlewares` | `src/domains/orders/http` |

These are the same in the two layouts:

| The code | Goes in |
| --- | --- |
| Runs before many routes, as "who is it?" | `src/http/middlewares`, or `src/mcp/middlewares` for MCP |
| Is a command of the whole application | `src/console/commands` |
| Connects to something when the application starts | `src/providers` |
| Reads a variable of the environment | `src/config`, and nowhere else |
| Is a text or a page for the customer | `resources/` |
| Is a file that the application writes | `storage/`, never inside `src/` |

Name the file after what it has: `order_controller.rs`, `order_service.rs`. A controller of MCP is `order_mcp_controller.rs`. Each new file needs its `mod` line in the `mod.rs` of the folder.

## By subject

A subject is a thing that the business talks about, as `orders`, `customers` or `billing`. It is not a kind of code, a table or a screen.

- **Two subjects use it?** It goes in the one that owns the data. The other one calls its service.
- **`mod.rs` is the door.** Keep each `mod` private and `pub use` only what other subjects call, so the compiler refuses the rest.
- **A subject that grew** gets a subject inside, as `customers/exams/`.
- **No `shared` or `common`.** What has no subject is named after what it does, as `src/money.rs`.

## When to suggest the change

By kind is right for a small project. Suggest `src/domains` **once**, in one or two sentences at the end of your answer, when one of these is true:

- A folder of one kind, as `src/services`, has more than about 30 files.
- Most changes of one subject open files in many folders, among many files of other subjects.

Say what you saw, with the number. **Never move the files without a yes.** When the person says no, write it in `AGENTS.md`, out of the block of Athenna, so nobody asks again.

After a yes, move one subject at a time, starting with the one that fewest others use. Only move the files and fix the paths: no other change in the same commit, and `athenna check` passes before the next one.

Folders do not fix a service that does too much. That is another task.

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

- `athenna guide core/structure`
- `athenna guide http/controllers`
- `athenna guide ioc/container#creating-services`
- `athenna guide http/middleware`
- `athenna guide artisan/console`
- `athenna guide ioc/providers`
- `athenna guide config/configuration#your-own-configuration-sections`
