//! The channels of many servers. Each server is another process of this same program, and
//! they reach Redis through a proxy that a test may cut. It needs the Redis of
//! `cargo xtask redis`.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::missing_errors_doc,
    missing_docs
)]

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use athenna_cache::StoreConfig;
use athenna_cache::redis::{Client, cmd};
use athenna_common::HttpClient;
use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_websocket::prelude::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};

const KEY: &str = "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

const REDIS: &str = "127.0.0.1:6382";

/// A name of its own for each test, as they run at once in the same Redis. Its keys go with it.
struct Prefix(String);

fn prefix(name: &str) -> Arc<Prefix> {
    Arc::new(Prefix(format!("ws-test-{name}-{}", std::process::id())))
}

impl Prefix {
    fn keys(&self) -> Vec<String> {
        let mut redis = Client::open(format!("redis://{REDIS}"))
            .unwrap()
            .get_connection()
            .unwrap();

        cmd("KEYS")
            .arg(format!("{}:*", self.0))
            .query(&mut redis)
            .unwrap()
    }
}

impl Drop for Prefix {
    fn drop(&mut self) {
        let keys = self.keys();
        let mut redis = Client::open(format!("redis://{REDIS}")).unwrap();

        if !keys.is_empty() {
            cmd("DEL").arg(keys).exec(&mut redis).unwrap();
        }
    }
}

fn configure(redis: &str, prefix: &str) {
    Env::set("APP_KEY", KEY);

    let store = StoreConfig::redis(format!("redis://{redis}")).prefix(prefix.into());

    Config::set("cache.stores.redis", store).unwrap();
    Config::set("websocket.store", "redis").unwrap();
}

async fn auth(ctx: Context) -> Result<()> {
    let token = ctx.request.header("authorization").map(ToString::to_string);
    let user = match token {
        Some(token) => Some(token.replace("Bearer ", "")),
        None => ctx.session.get::<String>("user")?,
    };

    ctx.data.set(
        "user",
        user.ok_or_else(|| UnauthorizedException::new("Who are you?"))?,
    );
    Ok(())
}

fn routes() {
    WebSocket::identify(async |ctx: Context| Ok(ctx.data.get::<String>("user").ok()));
    WebSocket::public("news");
    Route::group(|| {
        WebSocket::channel("orders.:id", async |_: Context| Ok(true))
            .middleware(auth)
            .on("move", async |ctx: ChannelContext| {
                ctx.others().send("moved", ctx.json::<Value>()?).await
            })
            .whispers();
        WebSocket::presence("rooms.:id", async |ctx: Context| {
            let user = ctx.data.get::<String>("user")?;

            Ok(Some(Member::new(&*user, json!({ "name": *user }))))
        })
        .middleware(auth);
        Route::post("/login/:user", async |ctx: Context| {
            ctx.session.regenerate()?;
            ctx.session
                .put("user", ctx.request.param::<String>("user")?)?;
            ctx.response.send(())
        });
        Route::post("/logout", async |ctx: Context| {
            ctx.session.invalidate()?;
            ctx.response.send(())
        });
    })
    .middleware("session");
    Route::post("/send/:channel/:event", async |ctx: Context| {
        let channel: String = ctx.request.param("channel")?;
        let event: String = ctx.request.param("event")?;

        WebSocket::to(channel)
            .except(&ctx)
            .send(&event, ctx.request.body())
            .await?;
        ctx.response.send(())
    });
    Route::post("/burst", async |ctx: Context| {
        for turn in 1..=BURST {
            WebSocket::to("orders.9").send("paid", turn).await?;
        }

        ctx.response.send(())
    });
    Route::post("/disconnect/:user", async |ctx: Context| {
        WebSocket::disconnect(ctx.request.param::<String>("user")?).await?;
        ctx.response.send(())
    });
}

/// Not a test: one of the servers, when another test starts this program again.
#[tokio::test(flavor = "multi_thread")]
async fn a_server() {
    let Ok(redis) = std::env::var("CLUSTER_REDIS") else {
        return;
    };

    configure(&redis, &std::env::var("CLUSTER_PREFIX").unwrap());
    Config::set("http.rate_limit.global", false).unwrap();
    Config::set("http.trusted_hosts", vec!["127.0.0.1"]).unwrap();
    routes();

    let port: u16 = std::env::var("CLUSTER_PORT").unwrap().parse().unwrap();

    Server::listen().host("127.0.0.1").port(port).await.unwrap();
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    eprintln!("ready");
    // The test that started it may be killed, and then its end of the pipe closes.
    std::thread::spawn(|| {
        std::io::stdin().lines().for_each(drop);
        std::process::exit(0);
    });
    tokio::signal::ctrl_c().await.unwrap();
    Server::close().await;
}

struct Node {
    process: Child,
    port: u16,
    /// Dropped after the process, with what it wrote.
    _prefix: Arc<Prefix>,
}

impl Node {
    async fn start(redis: &str, prefix: &Arc<Prefix>) -> Self {
        for _ in 0..5 {
            // Another program may take the free port first.
            if let Some(node) = Self::try_start(redis, prefix).await {
                return node;
            }
        }

        panic!("the server did not start");
    }

    async fn try_start(redis: &str, prefix: &Arc<Prefix>) -> Option<Self> {
        let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = free.local_addr().unwrap().port();

        drop(free);

        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_server", "--nocapture"])
            .env("CLUSTER_REDIS", redis)
            .env("CLUSTER_PREFIX", &prefix.0)
            .env("CLUSTER_PORT", port.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(process.stderr.take().unwrap()).lines();

        while lines.next_line().await.unwrap()? != "ready" {}

        // A full pipe would stop the server.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        Some(Self {
            process,
            port,
            _prefix: Arc::clone(prefix),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    async fn post(&self, path: &str, body: Value) {
        HttpClient::post(self.url(path)).body(body).await.unwrap();
    }

    async fn signal(&mut self, name: &str) {
        let id = self.process.id().unwrap().to_string();

        Command::new("kill")
            .args([name, &id])
            .status()
            .await
            .unwrap();
    }

    /// A browser of a person in a channel.
    async fn join(&self, user: &str, channel: &str) -> Browser {
        self.enter(("authorization", &format!("Bearer {user}")), channel)
            .await
    }

    async fn enter(&self, header: (&str, &str), channel: &str) -> Browser {
        let url = format!("ws://127.0.0.1:{}/websocket/app/key", self.port);
        let socket = WebSocket::connect(url).await.unwrap();
        let mut browser = Browser {
            socket,
            id: String::new(),
            channel: channel.to_string(),
            state: Value::Null,
        };
        let greeting = browser.next().await;

        browser.id = greeting["data"]["socket_id"].as_str().unwrap().to_string();

        let name = channel.split_once('-').map_or(channel, |(_, name)| name);
        let path = format!("/websocket/channels/{}", name.replace('.', "/"));
        let mut grant: Value = HttpClient::post(self.url(&path))
            .header(header.0, header.1)
            .body(json!({ "socket_id": browser.id }))
            .await
            .unwrap()
            .json()
            .unwrap();

        grant["channel"] = channel.into();
        browser
            .write(json!({ "event": "pusher:subscribe", "data": grant }))
            .await;

        let answer = browser.next().await;

        assert_eq!(
            answer["event"], "pusher_internal:subscription_succeeded",
            "{answer}"
        );
        browser.state = answer["data"].clone();
        browser
    }
}

struct Browser {
    socket: Socket,
    id: String,
    channel: String,
    state: Value,
}

impl Browser {
    async fn write(&mut self, message: Value) {
        self.socket.send(message).await.unwrap();
    }

    async fn read(&mut self, wait: Duration) -> Option<Value> {
        let message = tokio::time::timeout(wait, self.socket.receive())
            .await
            .ok()?
            .unwrap()?;
        let mut message: Value = message.json().unwrap();
        let data = message["data"].as_str().unwrap_or("null");

        message["data"] = serde_json::from_str(data).unwrap();
        Some(message)
    }

    async fn next(&mut self) -> Value {
        let message = self.read(Duration::from_secs(5)).await;

        message
            .unwrap_or_else(|| panic!("nothing came; closed with {:?}", self.socket.close_code()))
    }

    async fn gets(&mut self, event: &str, data: Value) {
        let message = self.next().await;

        assert_eq!(
            (message["event"].as_str().unwrap(), &message["data"]),
            (event, &data)
        );
    }

    async fn gets_nothing(&mut self) {
        let message = self.read(Duration::from_millis(300)).await;

        assert!(message.is_none(), "{message:?}");
        assert_eq!(self.socket.close_code(), None);
    }

    async fn says(&mut self, event: &str, data: Value) {
        let message = json!({ "event": event, "channel": self.channel, "data": data });

        self.write(message).await;
    }

    fn people(&self) -> &Value {
        &self.state["presence"]["ids"]
    }

    /// Wait for the server to close it, whatever comes before.
    async fn is_closed_in(&mut self, seconds: u64) {
        let closed = tokio::time::timeout(Duration::from_secs(seconds), async {
            while let Ok(Some(_)) = self.socket.receive().await {}
        });

        assert!(closed.await.is_ok(), "the connection is still open");
        assert_eq!(self.socket.close_code(), Some(4200));
    }
}

const OPEN: u8 = 0;

/// Every connection falls, and no other opens.
const CUT: u8 = 1;

/// The connections stay, and nothing passes.
const STUCK: u8 = 2;

/// Commands pass, and no connection may subscribe.
const DEAF: u8 = 3;

/// A way to Redis that a test cuts, without stopping the Redis of the others.
struct Proxy {
    address: String,
    state: Arc<AtomicU8>,
}

impl Proxy {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let state = Arc::new(AtomicU8::new(OPEN));
        let shared = Arc::clone(&state);

        tokio::spawn(async move {
            while let Ok((server, _)) = listener.accept().await {
                if shared.load(Ordering::Acquire) != CUT {
                    tokio::spawn(pass(server, Arc::clone(&shared)));
                }
            }
        });
        Self { address, state }
    }

    async fn set(&self, state: u8) {
        self.state.store(state, Ordering::Release);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn pass(mut server: TcpStream, state: Arc<AtomicU8>) {
    let mut redis = TcpStream::connect(REDIS).await.unwrap();
    let (mut up, mut down) = (vec![0; 65536], vec![0; 65536]);

    loop {
        match state.load(Ordering::Acquire) {
            CUT => return,
            STUCK => {
                tokio::time::sleep(Duration::from_millis(10)).await;
                continue;
            }
            _ => {}
        }

        tokio::select! {
            read = server.read(&mut up) => match read {
                Ok(size) if size > 0 && state.load(Ordering::Acquire) != STUCK => {
                    let is_deaf = state.load(Ordering::Acquire) == DEAF;

                    if is_deaf && up[..size].windows(9).any(|text| text == b"SUBSCRIBE") {
                        return;
                    }

                    redis.write_all(&up[..size]).await.unwrap();
                }
                Ok(size) if size > 0 => {}
                _ => return,
            },
            read = redis.read(&mut down) => match read {
                Ok(size) if size > 0 => server.write_all(&down[..size]).await.unwrap(),
                _ => return,
            },
            () = tokio::time::sleep(Duration::from_millis(10)) => {}
        }
    }
}

/// A burst that does not fit in what waits for Redis.
const BURST: usize = 10_050;

async fn two(name: &str) -> (Node, Node) {
    let prefix = prefix(name);

    tokio::join!(Node::start(REDIS, &prefix), Node::start(REDIS, &prefix))
}

#[tokio::test]
async fn a_message_reaches_the_browsers_of_every_server() {
    let (first, second) = two("fan").await;
    let mut ana = first.join("ana", "private-orders.7").await;
    let mut lima = second.join("lima", "private-orders.7").await;
    let mut other = second.join("lima", "private-orders.8").await;

    first
        .post("/send/orders.7/paid", json!({ "total": 42 }))
        .await;
    ana.gets("paid", json!({ "total": 42 })).await;
    lima.gets("paid", json!({ "total": 42 })).await;

    // Not to who caused it, who is in the other server.
    HttpClient::post(first.url("/send/orders.7/paid"))
        .header("x-socket-id", &lima.id)
        .body(json!({ "total": 1 }))
        .await
        .unwrap();
    ana.gets("paid", json!({ "total": 1 })).await;

    ana.says("client-move", json!({ "x": 1 })).await;
    lima.gets("moved", json!({ "x": 1 })).await;
    lima.says("client-typing", json!({ "on": true })).await;
    ana.gets("client-typing", json!({ "on": true })).await;
    ana.gets_nothing().await;
    lima.gets_nothing().await;
    other.gets_nothing().await;
}

#[tokio::test]
async fn a_program_without_browsers_sends_too() {
    let prefix = prefix("worker");
    let node = Node::start(REDIS, &prefix).await;
    let mut ana = node.join("ana", "private-orders.7").await;
    let mut room = node.join("ana", "presence-rooms.3").await;

    configure(REDIS, &prefix.0);
    routes();
    WebSocket::to("orders.7").send("paid", 1).await.unwrap();
    ana.gets("paid", json!(1)).await;

    let members = WebSocket::to("rooms.3").members().await.unwrap();

    assert_eq!(members, [Member::new("ana", json!({ "name": "ana" }))]);
    WebSocket::disconnect("ana").await.unwrap();
    ana.is_closed_in(2).await;
    room.is_closed_in(2).await;
}

#[tokio::test]
async fn another_application_hears_nothing() {
    let (first, second) = (prefix("one"), prefix("two"));
    let (first, second) = tokio::join!(Node::start(REDIS, &first), Node::start(REDIS, &second));
    let mut ana = first.join("ana", "presence-rooms.3").await;
    let mut lima = second.join("lima", "presence-rooms.3").await;

    assert_eq!(*lima.people(), json!(["lima"]));
    first.post("/send/rooms.3/paid", json!(1)).await;
    ana.gets("paid", json!(1)).await;
    lima.gets_nothing().await;
}

#[tokio::test]
async fn a_person_is_shown_once_among_the_servers() {
    let (first, mut second) = two("presence").await;
    let mut ana = first.join("ana", "presence-rooms.3").await;
    let lima = second.join("lima", "presence-rooms.3").await;
    let other = first.join("lima", "presence-rooms.3").await;
    let info = json!({ "user_id": "lima", "user_info": { "name": "lima" } });

    assert_eq!(*lima.people(), json!(["ana", "lima"]));
    assert_eq!(*other.people(), json!(["ana", "lima"]));
    ana.gets("pusher_internal:member_added", info.clone()).await;
    ana.gets_nothing().await;

    drop(other);
    ana.gets_nothing().await;
    drop(lima);

    let left = json!({ "user_id": "lima" });

    ana.gets("pusher_internal:member_removed", left.clone())
        .await;

    // A server that stops in order takes its people out at once.
    let _lima = second.join("lima", "presence-rooms.3").await;

    ana.gets("pusher_internal:member_added", info).await;
    second.signal("-INT").await;
    ana.gets("pusher_internal:member_removed", left).await;
}

#[tokio::test]
async fn an_empty_channel_leaves_nothing_in_redis() {
    let prefix = prefix("empty");
    let node = Node::start(REDIS, &prefix).await;
    let ana = node.join("ana", "presence-rooms.3").await;
    let lima = node.join("lima", "presence-rooms.3").await;

    // The people, their counts, the channels of the server, the servers, and the last place.
    assert_eq!(prefix.keys().len(), 5);
    drop((ana, lima));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(prefix.keys().len(), 2);
}

#[tokio::test]
async fn many_people_at_once_are_each_announced_once() {
    let (first, second) = two("crowd").await;
    let mut ana = first.join("ana", "presence-rooms.3").await;
    let mut crowd = Vec::new();

    for turn in 0..10 {
        let names: [String; 4] = std::array::from_fn(|place| format!("p{}", turn * 4 + place));
        let (a, b, c, d) = tokio::join!(
            first.join(&names[0], "presence-rooms.3"),
            second.join(&names[1], "presence-rooms.3"),
            first.join(&names[2], "presence-rooms.3"),
            second.join(&names[3], "presence-rooms.3"),
        );

        crowd.extend([a, b, c, d]);
    }

    // The list, and who came after it, are everyone, without a repetition.
    for browser in crowd.iter_mut().chain([&mut ana]) {
        let mut seen: Vec<String> = browser
            .people()
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap().to_string())
            .collect();

        while seen.len() < 41 {
            let message = browser.next().await;

            assert_eq!(message["event"], "pusher_internal:member_added");
            seen.push(message["data"]["user_id"].as_str().unwrap().to_string());
        }

        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 41);
        assert!(browser.read(Duration::from_millis(20)).await.is_none());
    }
}

#[tokio::test]
async fn a_server_that_dies_takes_its_people_with_it() {
    let (first, mut second) = two("death").await;
    let mut ana = first.join("ana", "presence-rooms.3").await;
    let _lima = second.join("lima", "presence-rooms.3").await;

    ana.next().await;
    second.signal("-KILL").await;

    let since = Instant::now();
    let message = ana.read(Duration::from_secs(50)).await.unwrap();

    assert_eq!(message["event"], "pusher_internal:member_removed");
    assert!(since.elapsed() > Duration::from_secs(15));
}

#[tokio::test]
async fn a_logout_in_one_server_closes_the_browser_in_the_other() {
    let (first, second) = two("logout").await;
    let login = HttpClient::post(first.url("/login/ana")).await.unwrap();
    let cookie = |response: &str| response.split(';').next().unwrap().to_string();
    let old = cookie(login.header("set-cookie").unwrap());
    let mut ana = second.enter(("cookie", &old), "private-orders.7").await;
    let mut phone = second.join("ana", "private-orders.7").await;
    // Another login of the same session, which has another id after it.
    let again = HttpClient::post(first.url("/login/ana"))
        .header("cookie", &old)
        .await
        .unwrap();
    let new = cookie(again.header("set-cookie").unwrap());

    ana.gets_nothing().await;
    HttpClient::post(first.url("/logout"))
        .header("cookie", &new)
        .await
        .unwrap();
    ana.is_closed_in(2).await;
    phone.gets_nothing().await;

    first.post("/disconnect/ana", json!({})).await;
    phone.is_closed_in(2).await;
}

#[tokio::test]
async fn a_server_without_redis_goes_on_alone_and_comes_back() {
    let prefix = prefix("outage");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut ana = first.join("ana", "private-orders.7").await;
    let mut lima = second.join("lima", "private-orders.7").await;

    proxy.set(CUT).await;

    let since = Instant::now();

    first.post("/send/orders.7/paid", json!(1)).await;
    first.post("/send/orders.7/paid", json!(2)).await;
    assert!(since.elapsed() < Duration::from_millis(1500));
    ana.gets("paid", json!(1)).await;
    ana.gets("paid", json!(2)).await;
    lima.gets_nothing().await;

    // The people of this server, and the change of who is in it.
    let mut room = first.join("ana", "presence-rooms.3").await;
    let other = first.join("bia", "presence-rooms.3").await;

    assert_eq!(*other.people(), json!(["ana", "bia"]));
    assert_eq!(room.next().await["data"]["user_id"], "bia");
    drop(other);
    assert_eq!(room.next().await["event"], "pusher_internal:member_removed");

    let refused = HttpClient::post(first.url("/disconnect/lima"))
        .await
        .unwrap_err();

    assert!(refused.to_string().contains("500"), "{refused}");
    proxy.set(OPEN).await;

    // What waited arrives in order, once.
    lima.gets("paid", json!(1)).await;
    lima.gets("paid", json!(2)).await;
    lima.is_closed_in(2).await;
    // Who saw people come and leave alone starts again. Nobody else lost anything.
    room.is_closed_in(5).await;
    second.post("/send/orders.7/paid", json!(3)).await;
    ana.gets("paid", json!(3)).await;
    ana.gets_nothing().await;

    let back = second.join("lima", "presence-rooms.3").await;

    assert_eq!(*back.people(), json!(["lima"]));
}

#[tokio::test]
async fn a_redis_that_does_not_answer_does_not_hold_the_requests() {
    let prefix = prefix("stuck");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut ana = first.join("ana", "private-orders.7").await;
    let mut lima = second.join("lima", "private-orders.7").await;

    proxy.set(STUCK).await;
    first.post("/send/orders.7/paid", json!(0)).await;
    // By now the server knows it, and nobody else waits.
    tokio::time::sleep(Duration::from_millis(1500)).await;

    for turn in 1..=10 {
        let since = Instant::now();

        first.post("/send/orders.7/paid", json!(turn)).await;
        assert!(since.elapsed() < Duration::from_millis(300), "{turn}");
    }

    for turn in 0..=10 {
        ana.gets("paid", json!(turn)).await;
    }

    proxy.set(OPEN).await;

    for turn in 0..=10 {
        lima.gets("paid", json!(turn)).await;
    }

    lima.gets_nothing().await;
}

#[tokio::test]
async fn a_server_that_lost_an_event_closes_its_browsers() {
    let prefix = prefix("burst");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut lima = second.join("lima", "private-orders.7").await;

    // The second server knows the first one from now on.
    first.join("ana", "private-orders.7").await;
    first.post("/send/orders.7/paid", json!(0)).await;
    lima.gets("paid", json!(0)).await;

    proxy.set(CUT).await;
    first.post("/burst", json!({})).await;
    first.post("/send/orders.7/paid", json!(1)).await;
    lima.gets_nothing().await;
    proxy.set(OPEN).await;
    lima.is_closed_in(8).await;
}

#[tokio::test]
async fn a_server_that_did_not_hear_closes_its_browsers() {
    let prefix = prefix("deaf");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut ana = first.join("ana", "private-orders.7").await;
    let mut lima = second.join("lima", "private-orders.7").await;

    proxy.set(CUT).await;
    second.post("/send/orders.7/paid", json!(1)).await;
    lima.gets("paid", json!(1)).await;
    ana.gets_nothing().await;
    proxy.set(OPEN).await;
    ana.is_closed_in(8).await;
    lima.gets_nothing().await;
}

#[tokio::test]
async fn who_enters_while_redis_is_slow_does_not_keep_a_wrong_list() {
    let prefix = prefix("slow");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut lima = second.join("lima", "presence-rooms.3").await;
    let _warm = first.join("ana", "private-orders.7").await;

    proxy.set(STUCK).await;

    let mut ana = first.join("ana", "presence-rooms.3").await;

    assert_eq!(*ana.people(), json!(["ana"]));
    proxy.set(OPEN).await;
    ana.is_closed_in(5).await;

    let back = first.join("ana", "presence-rooms.3").await;

    assert_eq!(*back.people(), json!(["ana", "lima"]));

    // She is there at the end, whatever was announced meanwhile.
    let mut last = Value::Null;

    while let Some(message) = lima.read(Duration::from_millis(500)).await {
        assert_eq!(message["data"]["user_id"], "ana");
        assert_ne!(message["event"], last);
        last = message["event"].clone();
    }

    assert_eq!(last, "pusher_internal:member_added");
}

#[tokio::test]
async fn a_short_loss_of_the_connection_closes_nobody() {
    let prefix = prefix("short");
    let proxy = Proxy::start().await;
    let (first, second) = tokio::join!(
        Node::start(&proxy.address, &prefix),
        Node::start(REDIS, &prefix)
    );
    let mut ana = first.join("ana", "private-orders.7").await;
    let mut lima = second.join("lima", "private-orders.7").await;

    // Redis receives messages again before this server hears them.
    proxy.set(CUT).await;
    proxy.set(DEAF).await;
    first.post("/send/orders.7/paid", json!(1)).await;
    ana.gets("paid", json!(1)).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    proxy.set(OPEN).await;
    lima.gets("paid", json!(1)).await;

    // The connections of a server that lost something close within 5 seconds.
    assert!(ana.read(Duration::from_secs(7)).await.is_none());
    assert_eq!(ana.socket.close_code(), None);
}
