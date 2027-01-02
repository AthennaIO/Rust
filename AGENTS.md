# Guide for coding agents

Athenna is a framework for many kinds of application: APIs, sites, command line tools, serverless functions and more. This repository is its Rust version, written package by package from the Node.js one.

## Before you write code

1. Read [ARCHITECTURE.md](ARCHITECTURE.md). Its decisions are not suggestions.
2. Read the sheet of the package in `docs/packages/`.
3. Check the stage in `inventory/<package>.md` (it is out of Git: write it with `tools/inventory/`). Do not start a package that has no approved plan.

## Rules

- Everything is in English: code, docs, tests, commits and files.
- The code of the application must stay simple. No lifetimes, `Arc`, `Box` or `Mutex` in what a project writes.
- Every public item has a description and every public function has an example.
- No `unwrap`, `expect` or `panic!` outside tests. Return an error.
- Do not invent an API. If the Node.js version has it, keep its name and behavior, or write in the inventory why it changed.
- Port every helper and every feature. Something is only left out when it has no meaning in Rust, or when the approved plan says so.
- Never write the name of a private project, a customer or a secret in this repository.

## Commands

```shell
cargo xtask check                      # run before you say it is done
cargo nextest run -p athenna-config    # tests of one package
cargo test --doc -p athenna-config     # examples of the docs of one package
```

Do not use plain `cargo test` for unit tests: it runs them in the same process, and a fake may leak from one to another.

## Packages

No package is ready yet. Each one adds a short example here when it is done.

### common (in progress)

```rust
use athenna_common::prelude::*;

#[derive(Debug, Error, Exception)]
pub enum BookingError {
    #[error("this time is already taken")]
    #[exception(status = 409, help = "Choose another time.")]
    TimeTaken,
}

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
pub enum DepositMode {
    Percentage, // "percentage" in the database and in JSON
    Fixed,
}

fn book(id: &str) -> Result<String> {
    if !Is::uuid(id) {
        return Err(Exception::new("the id is not valid").status(422));
    }

    Err(BookingError::TimeTaken)?
}
```

### config (in progress)

```rust
use athenna::prelude::*;

#[section("services.billing")]
pub struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    pub url: String,

    #[env("BILLING_API_KEY", required)]
    pub api_key: Secret<String>,
}

let url = &Config::get::<Billing>().url;

// In a test. The key uses the names of the fields.
Config::set("services.billing.url", "http://localhost:4000")?;
```

### ioc (in progress)

```rust
use athenna::prelude::*;

#[service] // one value for everybody; `#[service(transient)]` for a new one each time
pub struct Users {
    billing: Inject<Billing>, // found on its first use, so two services may receive each other

    #[value("app.name")]
    app_name: String,
}

#[service] // on the `impl` too, so a test can replace a method
impl Users {
    pub async fn find(&self, id: u32) -> Result<User> {
        // ...
    }
}

let users = Ioc::get::<Users>();

// In a test, with the feature `test` of the dev-dependency.
let find = Users::mock().find().resolve(user);
Ioc::instance(Billing::default()); // replaces the whole service

find.assert_called_once_with(7);
```

### crypt (in progress)

```rust
use athenna::prelude::*;

let token = Crypt::encrypt_string("the token of an API")?; // AES-256-GCM with `APP_KEY`
let ticket = Crypt::purpose("signup").expires_in(30.minutes()).encrypt(&user_id)?;
let code = Crypt::hmac("482910")?; // HMAC-SHA256 with the text of `APP_KEY`, in hex

let hash = Hash::make(&password).await?; // Argon2id, the lowest cost with `APP_ENV=test`
let ok = Hash::check(&password, &hash).await;
```

### test (in progress)

```rust
use athenna::prelude::*;

// In `[dev-dependencies]`: athenna = { version = "0.1", features = ["test"] }
#[athenna::test(setup = company, timeout = 30.seconds())] // APP_ENV=test, `.env.test`
#[case("Ana")]
async fn sends_the_welcome(company: String, name: &str) -> Result<()> {
    let send = Mailer::mock().send().returns(());
    let http = HttpClient::fake().with("api.example.com/*", json!({ "ok": true })); // the rest goes to the network

    Ioc::get::<Users>().create(name, &company).await?;

    send.assert_called_once_with(name, Match::any());
    http.assert_sent_count(1);
    assert_subset!(json!({ "name": name }), json!({ "name": "Ana" }));

    Ok(())
}
```

### logger (in progress)

```rust
use athenna::prelude::*;

#[config]
fn logging() -> Logging {
    Logging {
        channels: Logging::channels([
            ("stack", Channel::stack(["application", "file"])),
            ("file", Channel::file("storage/logs/athenna.log").formatter("json")),
        ]),
        hidden: Logging::hidden(["password", "token", "authorization", "cookie"]), // written as `***`
        ..Logging::default()
    }
}

let log = Log::create(json!({ "namespace": "Orders" }));

log.info(json!({ "msg": "Order shipped", "id": 7 })); // the fields go at the top of the JSON
Log::channel("audit")?.warn("The plan changed");      // fails without the channel
Log::channel_or_vanilla("exception").error("It failed");
```

### storage (in progress)

```rust
use athenna::prelude::*;

// In `Cargo.toml`: features = ["storage", "s3"]
let disk = Storage::disk("s3")?; // fails when the disk is not in the config

disk.put("users/1.json", "{}").metadata("owner", "7").await?; // the options of an action come after it
let json = disk.get("users/1.json").await?;
let upload = disk.get_signed_url("videos/1.mp4").method(SignedUrlMethod::Put).await?;

Storage::put("reports/monthly.csv", "name,total\nAna,42\n").await?; // the default disk, `STORAGE_DISK`

// In a test: the files stay in memory.
Config::set("storage.disks.s3", DiskConfig::fake())?;
```

### cache (in progress)

```rust
use athenna::prelude::*;

// In `Cargo.toml`: features = ["cache", "redis"]
Cache::set("users:1:name", "Ana").ttl(10.minutes()).await?; // without `.ttl()`, the `ttl` of the store
let name = Cache::get::<String>("users:1:name").await?;     // `None` when missing or expired
let users: u64 = Cache::remember("users:count", || async { count_users().await })
    .ttl(10.minutes())
    .await?;

if Cache::add("payments:7:paid", true).ttl(1.days()).await? {
    // Only the first one gets here, even among servers.
}

let sent = Cache::lock("invoices", 5.minutes()).get(|| async { send_invoices().await }).await?;

// In a test: no Redis needed.
Config::set("cache.stores.redis", StoreConfig::memory())?;
```

### throttle (in progress)

```rust
use athenna::prelude::*;

// In `Cargo.toml`: features = ["throttle"], and "redis" to share the counters among servers
let throttle = Throttle::build("example_api") // the counters live in the default store of the cache
    .add_rule(Rule::per_minute(600))
    .add_target(Target::new("first").with_metadata("first-key"))
    .add_target(Target::new("second").with_metadata("second-key"))
    .timeout(30.seconds()) // without it, `throttle.timeout` of the config: 5 minutes
    .retry_strategy(|retry| match retry.error.status {
        429 => Decision::retry_other().cooldown(1.minutes()),
        _ => Decision::fail(),
    });

let user = throttle
    .schedule(async |target| {
        let response = call_the_api(target.metadata()).await?;

        target.sync_state(Window::Minute, response.remaining).reset_in(response.reset).await?;

        Ok(response.user)
    })
    .await?; // dropping the future cancels the call

// In a test.
Config::set("throttle.timeout", 100.milliseconds())?;
```

### validator (in progress)

```rust
use athenna::prelude::*;

#[derive(Debug, Validate)]
pub struct CreateUser {
    /// The name shown in the profile. (the `///` is the description of the JSON Schema)
    #[validate(trim, min_length(2), max_length(60), example = "Ana")]
    pub name: String,
    #[validate(email)]
    pub email: String,
    pub age: Option<u8>,                     // missing or `null` is `None`, `"42"` is 42
    pub nickname: Sometimes<Option<String>>, // for a PATCH: missing, `null` or a value
    #[validate(min_length(12), confirmed)]   // and `password_confirmation`
    pub password: Password,                  // `***` in logs, `password.expose()` to hash it
    #[validate(max_length(10), each(uuid))]
    pub tag_ids: Vec<String>,
}

let user = CreateUser::validate(body).await?; // or a 422 with every error and its field

// A rule of the project, async: `#[validate(use(Slug))]` on a field.
struct Slug;

impl ValidationRule<String> for Slug {
    async fn validate(&self, value: &String, field: &mut Field) -> Result<()> {
        if !value.chars().all(|char| char.is_ascii_lowercase() || char == '-') {
            field.report("slug", "The {{ field }} field must be a slug");
        }

        Ok(())
    }
}
```

### view (in progress)

```rust
use athenna::prelude::*;

// resources/views/emails/welcome.edge: `Hello, {{ name }}!` ({{ }} escapes HTML, {{{ }}} does not)
let html = View::render("emails/welcome", json!({ "name": "Ana" })).await?;
let html = View::render("emails/welcome", user).sync()?; // without `.await`

View::add_property("app_name", "Athenna")?; // every template reads it
View::add_function("asset", |path: String| format!("/assets/{path}"));

// A template written by the users of the application: its data alone, within limits.
View::validate_safe(&text)?; // 422 with the line and what was refused
let message = View::render_raw(&text, data).safe().await?;
```

### artisan (in progress)

```rust
use athenna::prelude::*;

/// Exempt an account from its subscription. (the `///` is the description of `--help`)
#[command("account:exempt", load_app)] // `load_app` runs the providers before `handle()`
pub struct AccountExempt {
    /// The slug of the account.
    #[argument]
    slug: String, // `Option<String>` may be missing, `Vec<String>` takes the rest

    /// Remove the exemption.
    #[opt(short = 'r')]
    revoke: bool,

    subscriptions: Inject<Subscriptions>, // a field without an attribute is state
}

impl Command for AccountExempt {
    async fn handle(&mut self) -> Result<()> {
        if !self.prompt.confirm("Are you sure?").default(true).await? {
            return Ok(());
        }

        self.subscriptions.exempt(&self.slug, self.revoke).await?;
        self.logger.success(format!("Exemption changed for {}", self.slug));

        Ok(()) // an `Err` exits with 1, through `ConsoleExceptionHandler`
    }
}

// A small command as a function, in `src/routes/console.rs`.
#[routes(console)]
pub fn console() {
    Artisan::route("greet", async |command| {
        let name: String = command.argument("name")?;

        command.logger.info(format!("Hello, {name}!"));

        Ok(())
    })
    .argument("<name>", "Who to greet.");
}

Artisan::call("account:exempt acme --revoke").await?; // in the same process

// In a test of `tests/`: runs the program of the application.
let output = TestCommand::run("account:exempt acme").input("y\n").await;

output.assert_succeeded();
output.assert_logged("Exemption changed for acme");
```

### http (in progress)

```rust
use athenna::prelude::*;

#[controller] // a new one for each request; `#[controller(singleton)]` shares one
pub struct OrderController {
    orders: Inject<Orders>,
}

#[controller] // on the `impl` too: `Route::resource` finds its methods, OpenAPI reads its `///`
impl OrderController {
    /// Show an order. (the `///` is the summary of the route in OpenAPI)
    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let id: u64 = ctx.request.param("id")?; // a 404 when it is not a number
        let order = self.orders.find(id).await?;

        ctx.response.send(order)
    }

    pub async fn store(&self, ctx: Context<StoreOrder>) -> Result<Response> {
        let order = self.orders.create(ctx.request.body()).await?; // validated before the method

        ctx.response.status(201).send(order)
    }
}

#[derive(RouteSchema)]
#[response(201, body = Order)] // in OpenAPI, and `send()` keeps only the fields of `Order`
pub struct StoreOrder {
    body: NewOrder, // a `#[derive(Validate)]`: every problem of every part comes in one 422
}

#[middleware(name = "auth")]
pub struct Authenticate;

impl Middleware for Authenticate {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let Some(token) = ctx.request.header("authorization") else {
            return Err(UnauthorizedException::new("Send a token."));
        };

        ctx.data.set("token", token.to_string());

        Ok(()) // or `ctx.next().await` to run around the method
    }
}

Route::group(|| {
    Route::get("/orders/:id", OrderController::show).name("orders.show");
    Route::post("/orders", OrderController::store).rate_limit(RateLimit::per_minute(60));
    Route::resource::<UserController>("users").except([RouteResourceType::Delete]);
})
.prefix("/api")
.middleware("auth");

// `cargo artisan route:list -v` shows them, with what runs around each one.

// In a test, with the feature `test` of the dev-dependency.
TestRequest::new()
    .authorize("Bearer token")
    .post("/api/orders")
    .body(json!({ "item": "book" }))
    .await
    .assert_status_code(201)
    .assert_body_contains(json!({ "item": "book" }));
```

### vite (in progress)

```rust
use athenna::prelude::*;

// resources/views/index.edge, with `npx vite` running or after `npx vite build`:
//   @viteReactRefresh()
//   @vite(['resources/app/app.tsx'])
//   <link rel="icon" href="{{ asset('resources/app/favicon.svg') }}">

// React in the server: `createApp` of the first file of `ssrEntrypoints`, in `vite.config.js`.
let element = React::render("createApp", (ctx.request.base_url(), &props)).await?;

ctx.response.view("index", json!({ "element": element })).await // `{{{ element }}}`

// In a test without a build.
Config::set("vite.enabled", false)?;
```

### core (in progress)

```rust
use athenna::prelude::*;

// src/main.rs: reads `.env`, starts Tokio, and keeps `src/lib.rs` in the program.
#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().console().await // `./app serve`, `./app route:list`, and every command
}

// src/bin/lambda.rs, with the feature `aws-lambda`.
#[athenna::main]
async fn main() -> Result<()> {
    Ignite::new().http_server().aws_lambda().await
}

// src/routes/http.rs: called once by the boot, in the server, a command or a test.
#[routes]
pub fn http() {
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
}

// The providers boot one at a time, Athenna first, then by name, and shut down in reverse.
// Ctrl+C or SIGTERM waits for the requests, up to `http.shutdown_timeout`; a second Ctrl+C exits.

// In a test: the routes and the providers of `http`, without listening.
#[athenna::test(http)]
async fn the_application_is_up() {
    TestRequest::new().get("/health").await.assert_status_code(200);
}
```

### database (in progress)

```rust
use athenna::prelude::*;

// In `Cargo.toml`: features = ["postgres"]. `DB_URL`, or `DB_HOST`, `DB_PORT`, ...
let users = Database::table("users")
    .filter(col("active").eq(true) & (col("role").eq("admin") | col("role").eq("owner")))
    .order_by_desc("created_at")
    .timeout(5.seconds())   // past it, `E_QUERY_TIMEOUT`
    .find_many_as::<User>() // or `find_many()`: Vec<Record>, `user.get::<String>("name")?`
    .await?;

let page = Database::table("posts").order_by("id").paginate(filters.page, filters.limit).await?; // pages from 0
let sql = Database::table("users").filter(col("votes").gt(100)).to_sql()?; // without running it

// SQL of your own: values are sent apart from the text; `??` is a quoted name.
let orders = Database::raw("SELECT * FROM orders WHERE company_id = ? AND email = ?")
    .bind(company_id)
    .bind(email)
    .fetch_all()
    .await?;

// Every query inside joins it, in the functions it calls too. `Err` rolls back.
Database::transaction(async || {
    Database::table("stock").filter(col("id").eq(7)).decrement("quantity", 1).await?;
    Database::after_commit(async || send_the_email().await).await; // only after the commit

    Ok::<(), Exception>(())
})
.attempts(3) // again on a deadlock or a conflict of `Serializable`
.await?;

// In a test, with the feature `test`: each test runs in a transaction that never commits.
#[athenna::test]
async fn lists_the_orders() -> Result<()> {
    Database::raw("SELECT * FROM orders").fetch_all().await?;
    Database::assert_query_count(1); // catches a query inside a loop

    Ok(())
}

#[athenna::test(database = copy)] // a copy of the database, where commits are real
async fn sends_the_invoices() {
    TestCommand::run("invoices:send").await.assert_succeeded(); // another process sees it
}
```

### cli (in progress)

For a project that uses Athenna. In this repository, `cargo xtask check` runs the lint too, and `cargo run -p athenna-cli -- lint` runs it alone.

```shell
athenna lint             # long files and functions, useless comments, two languages, slop
athenna lint --baseline  # accept what exists today; later the numbers only go down
athenna check            # format, lint, clippy and tests, showing only what failed
athenna guide            # the guide of the version in use: a page, a section or a search
athenna map              # the routes, commands, services, tables and docs of the project, in short lines
athenna map Orders::find # what it uses, and the routes and commands that end up in it
athenna agents           # writes the rules, the skills and the helpers for coding agents
athenna ai:review        # reviews the change and the comments of its pull request, with your agent
athenna ai:review --post # writes the findings in the pull request, after you choose them
athenna ai:inspect GET /orders/:id # reads one route from the door to the answer, with your agent
```

### websocket (in progress)

```rust
use athenna::prelude::*;

// The client of a service, as the live voice of an AI.
let mut socket = WebSocket::connect("wss://api.example.com/live")
    .header("Authorization", format!("Bearer {key}"))
    .await?;
let sender = socket.sender(); // a copy that only sends, for another task

sender.send(json!({ "type": "start" })).await?; // `send_bytes()` for audio

while let Some(message) = socket.receive().await? {
    let event: Event = message.json()?;
}

// In a test, with the feature `test` of the dev-dependency.
let fake = WebSocket::fake().with("api.example.com/*", [json!({ "type": "ready" })]);

fake.assert_sent_count(1);

// The server, with `http`: a route whose method has the same `Socket`. The connection closes
// when the method returns. A middleware refuses before it opens; only the own site connects.
WebSocket::route("/orders/:id/live", OrderSocket::live)
    .middleware("auth")
    .origins(["https://app.example.com"]);

pub async fn live(&self, ctx: Context, mut socket: Socket) -> Result<()> {
    while let Some(message) = socket.receive().await? {
        socket.send(json!({ "saved": message.json::<Typing>()?.text })).await?;
    }

    Ok(())
}

let mut socket = TestRequest::new().get("/orders/7/live").websocket().await; // in memory

socket.assert_receives(json!({ "saved": "hello" })).await; // and `assert_refused(401)`

// The channels, with the feature `channels`: the middleware says who it is, `join` if it may
// enter. In the browser, `@athenna/websocket-browser`: `socket.channel('orders.7').on('paid', ..)`.
WebSocket::channel("orders.:id", OrderChannel::join) // `Result<bool>`, or `Option<Member>`
    .middleware("auth")
    .on("move", OrderChannel::moved); // `(&self, ctx: ChannelContext, data: Move)`, validated
WebSocket::presence("rooms.:id", RoomChannel::join).middleware("auth");

// A logout closes the connections of its browser. To close all the ones of a person:
WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<u64>("user_id").ok()));
WebSocket::disconnect(user_id).await?; // after the access was taken away

WebSocket::to("orders.7").except(&ctx).send("paid", json!({ "total": 42 })).await?;

// Many servers: the feature `redis` and `WEBSOCKET_STORE=redis`, a store of the cache.

let mut order = TestRequest::new().authorize("Bearer token").join("orders.7").await;

order.assert_receives("paid", json!({ "total": 42 })).await;
WebSocket::assert_sent("orders.7", "paid", json!({ "total": 42 }));
```

## Guide

The pages for who uses Athenna live in `crates/<crate>/guide/`, and `guide/menu.md` lists them. Each one starts with a summary under its title, `> **TL;DR** ...`: two or three sentences that already answer the common case. An agent reads it in `llms.txt` before it opens the page, so change it when the page changes. `crates/athenna/src/guide.rs` includes each page, so `cargo test --doc -p athenna-framework --all-features` runs its examples. `cargo xtask guide` checks the menu, the includes and the links.

- Write like the Laravel docs: "You may…", short sections, a colon before each example, tables for lists of methods.
- The first example of a page shows `use athenna::prelude::*;`, the next ones hide it with `# `.
- An example with `#[section(`, `#[config]`, `#[provider]`, `#[command(`, `Ioc::check(`, `Ioc::list(`, `Ioc::has(`, `Artisan::commands_info(`, `Artisan::has_command(`, `CommandLogger::fake(`, `CommandPrompt::fake(`, `TestCommand::set_artisan_path(`, `Artisan::route(`, `ConsoleKernel::register_exception_handler(`, `Route::register(`, `Route::list(`, `Route::fallback(`, `Route::url(`, `Route::signed_url(`, `Route::temporary_signed_url(`, `Server::listen(`, `Server::get_routes(`, `Server::get_swagger`, `Server::session_store(`, `TestRequest::`, `HttpKernel::register_exception_handler(`, `Database::listen(`, `Clock::travel(`, `Clock::travel_to(`, `Clock::freeze(`, `WebSocket::fake(`, `WebSocket::channel(`, `WebSocket::presence(`, `WebSocket::public(`, `WebSocket::identify(`, `#[middleware`, `#[interceptor`, `#[terminator`, `Server::middleware(`, `Server::intercept(`, `Server::terminate(`, `#[athenna::main]`, `#[routes`, `Ignite::` or `Server::aws_lambda(` is ```` ```rust standalone_crate ````: the examples share one program, and these register something for all of it, or read every route. `Route::get(` alone only adds a route, which no other example reads.
- Only neutral names in examples: Ana, Lima, example.com.
