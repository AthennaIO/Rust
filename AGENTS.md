# Guide for coding agents

Athenna is a web framework. This repository is its Rust version, written package by package from the Node.js one.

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
#[serde(rename_all = "camelCase")] // the names in JSON, in the errors and in the docs
pub struct CreateUser {
    /// The name shown in the profile. (the `///` is the description of the JSON Schema)
    #[validate(trim, min_length(2), max_length(60), example = "Ana")]
    pub name: String,
    #[validate(email)]
    pub email: String,
    pub age: Option<u8>,                     // missing or `null` is `None`, `"42"` is 42
    pub nickname: Sometimes<Option<String>>, // for a PATCH: missing, `null` or a value
    #[validate(min_length(12), confirmed)]   // and `passwordConfirmation`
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

// A small command as a function, written in `main` before `Artisan::parse()`.
Artisan::route("greet", async |command| {
    let name: String = command.argument("name")?;

    command.logger.info(format!("Hello, {name}!"));

    Ok(())
})
.argument("<name>", "Who to greet.");

Artisan::call("account:exempt acme --revoke").await?; // in the same process

// In a test of `tests/`: runs the program of the application.
let output = TestCommand::run("account:exempt acme").input("y\n").await;

output.assert_succeeded();
output.assert_logged("Exemption changed for acme");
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

## Guide

The pages for who uses Athenna live in `crates/<crate>/guide/`, and `guide/menu.md` lists them. `crates/athenna/src/guide.rs` includes each page, so `cargo test --doc -p athenna --all-features` runs its examples. `cargo xtask guide` checks the menu, the includes and the links.

- Write like the Laravel docs: "You may…", short sections, a colon before each example, tables for lists of methods.
- The first example of a page shows `use athenna::prelude::*;`, the next ones hide it with `# `.
- An example with `#[section(`, `#[config]`, `#[provider]`, `#[command(`, `Ioc::check(`, `Ioc::list(`, `Ioc::has(`, `Artisan::commands_info(`, `Artisan::has_command(`, `CommandLogger::fake(`, `CommandPrompt::fake(`, `TestCommand::set_artisan_path(`, `Artisan::route(`, `ConsoleKernel::register_exception_handler(`, `Route::register(`, `Route::list(`, `Server::listen(`, `Server::get_routes(`, `Server::get_swagger`, `TestRequest::`, `HttpKernel::register_exception_handler(`, `#[middleware`, `#[interceptor`, `#[terminator`, `Server::middleware(`, `Server::intercept(` or `Server::terminate(` is ```` ```rust standalone_crate ````: the examples share one program, and these register something for all of it, or read every route. `Route::get(` alone only adds a route, which no other example reads.
- Only neutral names in examples: Ana, Lima, example.com.
