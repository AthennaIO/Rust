use super::sql::tables;
use super::*;

const ROUTES: &str = r#"
use athenna::prelude::*;
use crate::orders::{self, OrderController};
use crate::billing::Billing;

#[routes]
pub fn http() {
    Route::group(|| {
        Route::get("/orders/:id", OrderController::show).name("orders.show");
        Route::group(admin).prefix("/admin").middleware("audit");
    })
    .prefix("/v1")
    .middleware("auth");

    Route::resource::<OrderController>("users.orders").only([RouteResourceType::Index]);
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
    Route::post("/hook", async |ctx: Context| {
        Ioc::get::<Billing>().receive(ctx.request.body()).await?;
        ctx.response.send(json!({ "orders": orders::count().await? }))
    });

    for file in ["robots.txt"] {
        Route::get(&format!("/{file}"), OrderController::index);
    }

    WebSocket::route("/live", OrderController::live);
}

fn admin() {
    Route::delete("/orders/:id", OrderController::delete);
}

#[routes(console)]
pub fn console() {
    Artisan::route("hello", async |command| Ok(()));
}
"#;

const ORDERS: &str = r#"
use athenna::prelude::*;
use crate::billing::{Billing, Payment};

const LATEST: &str = "SELECT o.id FROM orders o JOIN users u ON u.id = o.user_id";

#[middleware(name = "auth")]
pub struct Authenticate;

impl Middleware for Authenticate {
    async fn handle(&self, ctx: Context) -> Result<()> {
        Database::table("sessions").find_one().await?;
        Ok(())
    }
}

#[controller]
pub struct OrderController {
    orders: Inject<Orders>,
}

#[controller]
impl OrderController {
    pub async fn index(&self, ctx: Context) -> Result<Response> {
        ctx.response.send(json!({ "list": self.orders.latest().await?, "ok": true }))
    }

    pub async fn show(&self, ctx: Context) -> Result<Response> {
        let order = self.orders.find(ctx.request.param("id")?).await?;
        ctx.response.send(json!({ "total": order.total() }))
    }

    pub async fn delete(&self, ctx: Context) -> Result<Response> {
        Artisan::call("orders:clean --all").await?;
        ctx.response.send(())
    }

    pub async fn live(&self, ctx: Context, socket: Socket) -> Result<()> {
        Ok(())
    }
}

pub struct Order {
    cents: i64,
}

impl Order {
    pub fn total(&self) -> i64 {
        self.cents
    }
}

#[service]
pub struct Orders {
    billing: Inject<Billing>,
}

impl Orders {
    pub async fn latest(&self) -> Result<Vec<Order>> {
        Database::raw(LATEST).fetch_all().await
    }

    pub async fn find(&self, id: i64) -> Result<Order> {
        Database::table("orders").join("items", "a", "b").find_or_fail().await
    }

    pub async fn refund(&self, id: i64) -> Result<()> {
        let order = self.find(id).await?;

        self.billing.refund(order.total()).await?;
        Database::table("orders").filter(col("id").eq(id)).update(json!({})).await?;
        load(|found| found.total());
        Ok(())
    }
}

pub async fn count() -> Result<u64> {
    Database::table("orders").count().await
}

#[command("orders:clean")]
pub struct Clean {
    orders: Inject<Orders>,
}

impl Command for Clean {
    async fn handle(&mut self) -> Result<()> {
        self.orders.refund(1).await
    }
}

#[cfg(test)]
mod tests {
    fn nobody_sees_this() {
        super::count();
    }
}
"#;

const BILLING: &str = r#"
#[service]
pub struct Billing;

impl Billing {
    pub async fn refund(&self, cents: i64) -> Result<()> {
        HttpClient::builder().post("https://pay.example.com/refunds").await?;
        Ok(())
    }

    pub async fn receive(&self, body: Json) -> Result<()> {
        Log::info("see https://example.com/docs");
        Database::raw("INSERT INTO events (id) VALUES (?)").execute().await?;
        Ok(())
    }
}
"#;

fn files() -> Files {
    let sources = [
        ("src/billing.rs", BILLING),
        ("src/orders.rs", ORDERS),
        ("src/routes.rs", ROUTES),
    ];

    Files {
        sources: sources
            .map(|(path, text)| Source::parse(path, text).unwrap())
            .into(),
        docs: vec![("docs/refunds.md".to_string(), "Refunds".to_string())],
        unread: vec!["src/broken.rs".to_string()],
    }
}

fn show(what: &str) -> String {
    Map::new(&files()).show(what).unwrap().0
}

fn has(text: &str, lines: &[&str]) {
    for line in lines {
        assert!(text.contains(line), "`{line}` is not in:\n{text}");
    }
}

#[test]
fn shows_the_routes_with_what_their_groups_give() {
    let text = show("");

    has(
        &text,
        &[
            "GET /v1/orders/:id > OrderController::show  [auth]  src/orders.rs:",
            "DELETE /v1/admin/orders/:id > OrderController::delete  [auth, audit]",
            "GET /users/:user_id/orders > OrderController::index",
            "GET /health > closure  src/routes.rs:",
            "WS /live > OrderController::live",
            "the code builds the path of `GET /{file}`",
            "orders:clean: Clean",
            "  hello  src/routes.rs:",
            "Orders: latest, find, refund",
            "auth: Authenticate",
            "events, items, orders, sessions, users",
            "docs/refunds.md: Refunds",
            "src/broken.rs was not read",
        ],
    );
    assert_eq!(text.matches("/admin/orders/:id").count(), 1);
    assert!(!text.contains("nobody_sees_this"));
}

#[test]
fn follows_a_route_until_the_tables_and_the_other_services() {
    let text = show("DELETE /v1/admin/orders/:order_id");

    has(
        &text,
        &[
            "runs before: auth, audit",
            "    reads: items, sessions\n    changes: orders\n",
            "calls other services: pay.example.com",
            "1 thing(s) in doubt",
            "  > Authenticate::handle",
            "reads: sessions",
            "  > OrderController::delete",
            "runs the command: orders:clean",
            "    > Clean::handle",
            "      > Orders::refund",
            "changes: orders",
            "calls: pay.example.com",
            "> Order::total",
        ],
    );
    has(
        &show("/hook"),
        &["> Billing::receive", "changes: events", "> orders::count"],
    );
    has(
        &show("/hook"),
        &[
            "reads: orders",
            "calls other services: nothing",
            "nothing is in doubt",
        ],
    );
}

#[test]
fn says_what_depends_on_a_function_and_on_a_table() {
    has(
        &show("Orders::find"),
        &[
            "service Orders::find  src/orders.rs:",
            "reads: items, orders",
            "used by:\n    OrderController::show",
            "Orders::refund",
            "GET /v1/orders/:id\n",
            "DELETE /v1/admin/orders/:id\n",
            "command orders:clean\n",
        ],
    );
    has(
        &show("orders"),
        &[
            "table orders",
            "changes it",
            "orders::count  src/orders.rs:",
            "POST /hook\n",
        ],
    );
}

/// The closure says nothing about the type of `found`.
#[test]
fn a_call_that_the_code_does_not_prove_is_a_doubt() {
    has(
        &show("Orders::refund"),
        &["not sure: total() in line", "may be Order::total"],
    );
    has(
        &show("Order::total"),
        &["1 thing(s) in doubt", "maybe used by:\n    Orders::refund"],
    );
}

/// Which one runs depends on who creates the value.
#[test]
fn a_trait_gives_its_functions_and_leaves_the_others_in_doubt() {
    let text = r#"
trait Payment {
    fn charge(&self) -> i64;

    fn charge_twice(&self) -> i64 {
        audit()
    }
}

struct Card;

impl Payment for Card {
    fn charge(&self) -> i64 {
        1
    }
}

fn audit() -> i64 {
    2
}

fn known(card: Card) {
    card.charge_twice();
}

fn any(payment: &dyn Payment) {
    payment.charge();
}
"#;
    let files = Files {
        sources: vec![Source::parse("src/pay.rs", text).unwrap()],
        docs: Vec::new(),
        unread: Vec::new(),
    };
    let map = Map::new(&files);
    let show = |what: &str| map.show(what).unwrap().0;

    has(
        &show("known"),
        &[
            "> Payment::charge_twice",
            "> pay::audit",
            "nothing is in doubt",
        ],
    );
    has(
        &show("any"),
        &["not sure: charge() in line", "Card::charge"],
    );
}

/// "Nothing is in doubt" is a promise, so what hides a call from a reader takes it away.
#[test]
fn what_the_code_hides_is_a_doubt() {
    let text = r#"
use athenna::prelude::*;

const ORDERS: &str = "orders";

pub struct Mailer;

impl Mailer {
    pub fn notify(&self) {}
    pub fn find(&self) {}
}

macro_rules! send {
    ($mailer:expr) => { $mailer.notify() };
}

fn audit() {}

type Post = Mailer;
struct Shared(Mailer);
impl Deref for Shared {}
struct Keeps<Sender> { sender: Sender }
impl<Sender: Finds> Keeps<Sender> {
    fn by_generic_field(&self) { self.sender.find(); }
}
trait Finds { fn find(&self); }

fn by_common_deref(shared: Shared) { shared.find(); }
fn by_boxed(run: Box<dyn Fn()>) { run(); }
fn by_trait(mailer: Mailer) { Finds::find(&mailer); }
fn sure_type(post: Post) { post.notify(); }
fn sure_shared() { let one = Arc::new(Mailer); one.notify(); }

fn by_macro(mailer: Mailer) { send!(mailer); }
fn by_deref(wrapper: Wrapper) { wrapper.notify(); }
fn by_generic<T: Finds>(one: T) { one.find(); }
fn by_parameter(run: fn()) { run(); }
fn by_field(holder: Holder) { (holder.run)(); }
fn by_table(name: &str) { Database::table(name).count(); }
fn by_query(name: &str) { Database::raw(&format!("SELECT * FROM {name}")).fetch_all(); }
fn by_command(name: &str) { Artisan::call(name); }
fn by_address(url: &str) { HttpClient::builder().get(url); }

fn sure_select(mailer: Mailer) { tokio::select! { _ = mailer.notify() => {} } }
fn sure_alias() { use self::audit as check; check(); }
fn sure_constant() { Database::table(ORDERS).delete(); }
fn sure_closure() { let run = || audit(); run(); }
"#;
    let mut files = Files {
        sources: vec![Source::parse("src/hidden.rs", text).unwrap()],
        docs: Vec::new(),
        unread: Vec::new(),
    };
    let show = |files: &Files, what: &str| Map::new(files).show(what).unwrap().0;

    for what in [
        "by_macro",
        "by_deref",
        "by_common_deref",
        "by_generic",
        "Keeps::by_generic_field",
        "by_parameter",
        "by_boxed",
        "by_field",
        "by_trait",
        "by_table",
        "by_query",
        "by_command",
        "by_address",
    ] {
        has(&show(&files, what), &["1 thing(s) in doubt", "in line"]);
    }

    for (what, line) in [
        ("select", "> Mailer::notify"),
        ("type", "> Mailer::notify"),
        ("shared", "> Mailer::notify"),
        ("alias", "> hidden::audit"),
        ("constant", "changes: orders"),
        ("closure", "> hidden::audit"),
    ] {
        has(
            &show(&files, &format!("sure_{what}")),
            &["nothing is in doubt", line],
        );
    }

    files.unread.push("src/broken.rs".to_string());
    has(
        &show(&files, "sure_alias"),
        &["not read, invalid Rust now: src/broken.rs"],
    );
}

#[test]
fn a_global_middleware_is_in_every_route() {
    let text = r#"
#[middleware(global)]
struct Tenant;

impl Middleware for Tenant {
    async fn handle(&self, ctx: Context) -> Result<()> {
        Database::table("tenants").find_one().await?;
        Ok(())
    }
}

struct Session;

impl Middleware for Session {
    async fn handle(&self, ctx: Context) -> Result<()> {
        Database::table("sessions").update(json!({})).await?;
        Ok(())
    }
}

#[routes]
fn http() {
    Server::middleware(Session::new());
    Server::intercept(async |ctx: Context| count().await);
    Route::get("/health", async |ctx: Context| ctx.response.send("ok"));
}

async fn count() {
    Database::table("visits").increment("total", 1).await;
}
"#;
    let files = Files {
        sources: vec![Source::parse("src/server.rs", text).unwrap()],
        docs: Vec::new(),
        unread: Vec::new(),
    };
    let map = Map::new(&files);
    let (text, json) = map.show("/health").unwrap();

    has(
        &text,
        &[
            "runs before: Session (every request), closure src/server.rs:",
            "Tenant (every request)",
            "reads: tenants\n    changes: sessions, visits\n",
        ],
    );
    // A program has to see that it calls nothing, as a person does.
    assert_eq!(
        json[0]["in_total"]["calls_other_services"],
        serde_json::json!([])
    );
    has(&map.show("tenants").unwrap().0, &["GET /health"]);
    has(
        &map.show("").unwrap().0,
        &["every request runs before: Session"],
    );
}

#[test]
fn a_text_finds_the_lines_and_an_unknown_one_is_an_error() {
    let text = show("refund");

    has(
        &text,
        &["Orders: latest", "Billing: refund", "docs/refunds.md"],
    );
    assert!(!text.contains("/health"));
    assert!(Map::new(&files()).show("invoices").is_err());
}

#[test]
fn reads_the_tables_of_a_query() {
    let of = |text: &str| {
        let mut tables = tables(text);

        tables.sort();
        tables.dedup();
        tables
            .iter()
            .map(|(name, changes)| format!("{name}{}", if *changes { "!" } else { "" }))
            .collect::<Vec<_>>()
            .join(" ")
    };

    assert_eq!(
        of("SELECT * FROM orders o, users AS u WHERE o.a = 1"),
        "orders users"
    );
    assert_eq!(
        of("select id from public.orders for update"),
        "public.orders"
    );
    assert_eq!(
        of("INSERT INTO a (id) SELECT id FROM b ON CONFLICT DO UPDATE SET x = 1"),
        "a! b"
    );
    assert_eq!(of("DELETE FROM a WHERE id IN (SELECT id FROM b)"), "a! b");
    assert_eq!(
        of("UPDATE a SET x = 'from nowhere' WHERE y IS DISTINCT FROM z"),
        "a!"
    );
    assert_eq!(
        of("WITH last AS (SELECT * FROM a) SELECT * FROM last JOIN b USING (id)"),
        "a b"
    );
    assert_eq!(
        of("SELECT extract(epoch FROM at) FROM generate_series(1, 7)"),
        ""
    );

    for text in [
        "Update the order",
        "Select a date from the list",
        "update the order",
        "hello",
    ] {
        assert_eq!(of(text), "", "{text}");
    }
}
