//! The sessions of the routes with the middleware `session`, in each store.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_http::{Identity, SessionStore, Write};
use tokio::sync::Notify;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";

fn setup(driver: &str) {
    Env::set("APP_KEY", KEY);
    Config::clear();
    Config::set("app.environment", "test").unwrap();
    Config::set("http.session.driver", driver).unwrap();
}

/// The `Set-Cookie` of the session.
fn session_cookie(response: &TestResponse) -> String {
    response.headers()["set-cookie"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|each| each.as_str())
        .find(|each| each.starts_with("athenna_session="))
        .unwrap()
        .to_string()
}

fn routes() {
    Route::group(|| {
        Route::post("/theme", async |ctx: Context| {
            let theme = ctx.request.input::<String>("theme")?.unwrap_or_default();

            ctx.session.put("settings.theme", theme)?;
            ctx.response.send(())
        });
        Route::get("/theme", async |ctx: Context| {
            ctx.response
                .send(json!({ "theme": ctx.session.get::<String>("settings.theme")? }))
        });
        Route::post("/login", async |ctx: Context| {
            ctx.session.regenerate()?;
            ctx.session.put("user_id", 7)?;
            ctx.response.send(json!({ "id": ctx.session.id()? }))
        });
        Route::post("/logout", async |ctx: Context| {
            ctx.session.invalidate()?;
            ctx.response.send(())
        });
        Route::get("/me", async |ctx: Context| {
            ctx.response.send(json!({
                "user": ctx.session.get::<u64>("user_id")?,
                "id": ctx.session.id()?,
                "token": ctx.session.token()?,
            }))
        });
    })
    .middleware("session");
}

/// Login, a page that reads the session, and a logout, in a store.
async fn a_user_logs_in_and_out() {
    routes();

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await
        .assert_status_code(200)
        .assert_session_has("settings.theme", "dark")
        .assert_cookie_present("athenna_session");
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));

    let before = request.get("/me").await.json();
    let login = request.post("/login").await;

    // A login gives a new id, and keeps the values.
    assert_ne!(login.json()["id"], before["id"]);
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));

    let me = request.get("/me").await.json();

    assert_eq!(me["user"], 7);
    assert_ne!(me["token"], before["token"]);

    request
        .post("/logout")
        .await
        .assert_session_missing("user_id");

    let after = request.get("/me").await.json();

    assert_eq!(after["user"], json!(null));
    assert_ne!(after["id"], me["id"]);
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn a_session_lives_in_its_cookie() {
    setup("cookie");
    a_user_logs_in_and_out().await;

    // The cookie keeps the values, encrypted, and lasts as long as the session.
    let response = TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    let cookie = session_cookie(&response);

    assert!(!cookie.contains("dark"), "{cookie}");
    assert!(
        cookie.contains("; Max-Age=7200; ") && cookie.contains("; HttpOnly; SameSite=Lax"),
        "{cookie}"
    );
}

#[tokio::test]
async fn a_session_lives_in_the_memory() {
    setup("memory");
    a_user_logs_in_and_out().await;
}

#[tokio::test]
async fn a_session_lives_in_a_file_that_only_the_process_reads() {
    let dir = std::env::temp_dir().join(format!("athenna-sessions-{}", Uuid::new_v4()));

    setup("file");
    Config::set("http.session.dir", dir.to_str().unwrap()).unwrap();
    a_user_logs_in_and_out().await;

    let response = TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    let id: String = response.cookie("athenna_session").unwrap();
    let file = dir.join(&id);

    assert_eq!(id.len(), 40);
    assert!(std::fs::read_to_string(&file).unwrap().contains("dark"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }

    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn a_session_lives_in_a_store_of_the_cache() {
    setup("cache");
    Config::set("http.session.store", "memory").unwrap();
    a_user_logs_in_and_out().await;
}

/// A slow request saves its session after a logout in another tab destroyed it, so the
/// store must keep it destroyed, and a session idle for longer than its lifetime is gone.
async fn a_store_of_the_server_keeps_a_session_destroyed() {
    static STARTED: LazyLock<Notify> = LazyLock::new(Notify::new);
    static RELEASE: LazyLock<Notify> = LazyLock::new(Notify::new);

    routes();
    Route::get("/slow", async |ctx: Context| {
        STARTED.notify_one();
        RELEASE.notified().await;
        ctx.session.put("seen", true)?;
        ctx.response.send(())
    })
    .middleware("session");

    let request = TestRequest::new();
    let before = request.post("/login").await.json()["id"].clone();

    let (_, _) = tokio::join!(request.get("/slow"), async {
        STARTED.notified().await;
        request.post("/logout").await;
        RELEASE.notify_one();
    });

    // The cookie of the slow request has the old id again, which nothing keeps.
    let after = request.get("/me").await.json();

    assert_ne!(after["id"], before, "the old session came back");
    assert_eq!(after["user"], json!(null));

    // A lifetime of 0 minutes: every session is already idle for too long.
    Config::set("http.session.lifetime", 0).unwrap();
    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn the_memory_keeps_a_session_destroyed_and_forgets_an_idle_one() {
    setup("memory");
    a_store_of_the_server_keeps_a_session_destroyed().await;
}

#[tokio::test]
async fn the_files_keep_a_session_destroyed_and_forget_an_idle_one() {
    let dir = std::env::temp_dir().join(format!("athenna-sessions-{}", Uuid::new_v4()));

    setup("file");
    Config::set("http.session.dir", dir.to_str().unwrap()).unwrap();
    a_store_of_the_server_keeps_a_session_destroyed().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(feature = "cache")]
#[tokio::test]
async fn the_cache_keeps_a_session_destroyed_and_forgets_an_idle_one() {
    setup("cache");
    Config::set("http.session.store", "memory").unwrap();
    a_store_of_the_server_keeps_a_session_destroyed().await;
}

#[tokio::test]
async fn the_lottery_deletes_the_old_files_of_sessions_only() {
    let dir = std::env::temp_dir().join(format!("athenna-sessions-{}", Uuid::new_v4()));
    let old = std::time::SystemTime::now() - Duration::from_secs(3 * 60 * 60);
    let age = |name: &str| {
        let file = std::fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap();

        file.set_modified(old).unwrap();
    };

    setup("file");
    Config::set("http.session.dir", dir.to_str().unwrap()).unwrap();
    // Every request draws the lottery.
    Config::set("http.session.lottery", (1, 1)).unwrap();
    routes();

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;

    let kept: String = request.get("/me").await.json()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let idle = "b".repeat(40);

    std::fs::write(dir.join(&idle), "{}").unwrap();
    std::fs::write(dir.join(".gitignore"), "*").unwrap();
    std::fs::write(dir.join("notes.txt"), "").unwrap();
    age(&idle);
    age(".gitignore");
    age("notes.txt");

    request.get("/theme").await;

    // The cleaning runs in a task of its own.
    for _ in 0..100 {
        if !dir.join(&idle).exists() {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(!dir.join(&idle).exists());
    assert!(dir.join(&kept).exists());
    assert!(dir.join(".gitignore").exists());
    assert!(dir.join("notes.txt").exists());

    // A lottery that never wins does not divide by zero.
    Config::set("http.session.lottery", (0, 0)).unwrap();
    request.get("/theme").await.assert_status_code(200);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// A store that remembers what it was asked.
#[derive(Clone, Default)]
struct Recorder {
    sessions: Arc<Mutex<HashMap<String, String>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Recorder {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl SessionStore for Recorder {
    async fn read(&self, id: &str, _: Duration) -> Result<Option<String>> {
        Ok(self.sessions.lock().unwrap().get(id).cloned())
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        _: Duration,
        identity: &Identity,
        write: Write,
    ) -> Result<()> {
        let mut sessions = self.sessions.lock().unwrap();

        self.calls
            .lock()
            .unwrap()
            .push(format!("write {write:?} {}", identity.ip()));

        if write == Write::New || sessions.contains_key(id) {
            sessions.insert(id.to_string(), payload);
        }

        Ok(())
    }

    async fn destroy(&self, id: &str) -> Result<()> {
        self.calls.lock().unwrap().push("destroy".to_string());
        self.sessions.lock().unwrap().remove(id);

        Ok(())
    }
}

#[tokio::test]
async fn a_store_of_the_project_is_chosen_by_its_name() {
    setup("recorder");

    let recorder = Recorder::default();

    Server::session_store("recorder", recorder.clone());
    routes();

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    request.get("/theme").await;
    request.post("/login").await;

    assert_eq!(
        recorder.calls(),
        [
            "write New 127.0.0.1",
            "write Existing 127.0.0.1",
            "destroy",
            "write New 127.0.0.1",
        ]
    );
}

#[tokio::test]
async fn a_session_destroyed_during_the_request_stays_destroyed() {
    setup("recorder");

    let recorder = Recorder::default();
    let other_tab = recorder.clone();

    Server::session_store("recorder", recorder.clone());
    Route::get("/slow", async |ctx: Context| {
        ctx.session.put("seen", true)?;
        ctx.response.send(())
    })
    .middleware("session")
    // A logout in another tab, while this request runs.
    .middleware(move |_: Context| {
        let other_tab = other_tab.clone();

        async move {
            other_tab.sessions.lock().unwrap().clear();

            Ok(())
        }
    });

    let request = TestRequest::new();

    request.get("/slow").await;
    request.get("/slow").await;

    assert!(recorder.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_session_kept_by_the_server_may_be_encrypted() {
    setup("recorder");
    Config::set("http.session.encrypt", true).unwrap();

    let recorder = Recorder::default();

    Server::session_store("recorder", recorder.clone());
    routes();

    let request = TestRequest::new();

    request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;

    let kept: Vec<String> = recorder
        .sessions
        .lock()
        .unwrap()
        .values()
        .cloned()
        .collect();

    assert_eq!(kept.len(), 1);
    assert!(!kept[0].contains("dark"), "{kept:?}");
    request
        .get("/theme")
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));
}

#[tokio::test]
async fn a_driver_that_does_not_exist_answers_500() {
    setup("nowhere");
    routes();

    TestRequest::new()
        .get("/theme")
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn a_route_without_the_middleware_has_no_session() {
    setup("cookie");
    Config::set("app.debug", true).unwrap();
    Route::get("/orders", async |ctx: Context| {
        ctx.session.put("seen", true)?;
        ctx.response.send(())
    });

    TestRequest::new()
        .get("/orders")
        .await
        .assert_status_code(500)
        .assert_body_contains(json!({ "code": "E_NO_SESSION" }));
}

#[tokio::test]
async fn a_flashed_value_lasts_until_the_end_of_the_next_request() {
    setup("cookie");
    Route::group(|| {
        Route::post("/posts", async |ctx: Context| {
            ctx.session.flash("status", "Post published!")?;
            ctx.session.now("draft", "only now")?;
            ctx.response.send(())
        });
        Route::get("/posts", async |ctx: Context| {
            ctx.response.send(json!({
                "status": ctx.session.get::<String>("status")?,
                "draft": ctx.session.get::<String>("draft")?,
            }))
        });
        Route::get("/preview", async |ctx: Context| {
            ctx.session.reflash()?;
            ctx.response.send(())
        });
    })
    .middleware("session");

    let request = TestRequest::new();

    request
        .post("/posts")
        .await
        .assert_session_has("status", "Post published!")
        .assert_session_missing("draft");
    request
        .get("/posts")
        .await
        .assert_body_deep_equal(json!({ "status": "Post published!", "draft": null }));
    request
        .get("/posts")
        .await
        .assert_body_deep_equal(json!({ "status": null, "draft": null }));

    // `reflash()` keeps it for one more request.
    request.post("/posts").await;
    request.get("/preview").await;
    request
        .get("/posts")
        .await
        .assert_body_contains(json!({ "status": "Post published!" }));
    request
        .get("/posts")
        .await
        .assert_body_contains(json!({ "status": null }));
}

#[tokio::test]
async fn a_session_is_saved_when_the_method_fails() {
    setup("cookie");
    Route::post("/orders", async |ctx: Context| {
        ctx.session.flash("error", "The order is not valid.")?;

        Err::<Response, _>(UnprocessableEntityException::new("Not valid."))
    })
    .middleware("session");

    TestRequest::new()
        .post("/orders")
        .await
        .assert_status_code(422)
        .assert_session_has("error", "The order is not valid.")
        .assert_cookie_present("athenna_session");
}

#[tokio::test]
async fn a_session_keeps_the_last_page_that_the_user_saw() {
    setup("cookie");
    Route::group(|| {
        Route::get("/dashboard", async |ctx: Context| ctx.response.send(()));
        Route::get("/previous", async |ctx: Context| {
            ctx.response
                .send(json!({ "previous": ctx.session.previous_url()? }))
        });
    })
    .middleware("session");

    let request = TestRequest::new();

    request.get("/dashboard?tab=orders").await;
    // A request of a script is not a page.
    request
        .get("/previous")
        .header("X-Requested-With", "XMLHttpRequest")
        .await
        .assert_body_deep_equal(json!({ "previous": "http://localhost/dashboard?tab=orders" }));
}

#[tokio::test]
async fn a_session_idle_for_longer_than_its_lifetime_starts_again() {
    setup("cookie");
    routes();

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // A session of the store `cookie`, as the application writes it.
    let session = |last_activity: u64| {
        json!({
            "id": "a".repeat(40),
            "data": { "settings": { "theme": "dark" } },
            "token": "b".repeat(40),
            "last_activity": last_activity,
        })
        .to_string()
    };

    TestRequest::new()
        .get("/theme")
        .cookie("athenna_session", session(now - 60))
        .await
        .assert_body_deep_equal(json!({ "theme": "dark" }));
    TestRequest::new()
        .get("/theme")
        .cookie("athenna_session", session(now - 7201))
        .await
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn a_session_may_end_when_the_browser_closes() {
    setup("cookie");
    Config::set("http.session.expire_on_close", true).unwrap();
    routes();

    let response = TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;

    assert!(!session_cookie(&response).contains("Max-Age"));
}

#[tokio::test]
async fn a_session_cookie_that_was_changed_starts_a_new_session() {
    setup("cookie");
    routes();

    TestRequest::new()
        .get("/theme")
        .header("Cookie", "athenna_session=eyJpZCI6ImEifQ")
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "theme": null }));
}

#[tokio::test]
async fn the_cookie_of_the_session_is_never_plain() {
    setup("cookie");
    Config::set("http.cookies.plain", ["athenna_session"]).unwrap();
    routes();

    TestRequest::new()
        .get("/theme")
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn a_session_too_big_for_its_cookie_fails_in_the_tests() {
    setup("cookie");
    routes();

    TestRequest::new()
        .post("/theme")
        .body(json!({ "theme": "a".repeat(5000) }))
        .await
        .assert_status_code(500);
}

#[tokio::test]
async fn a_test_puts_values_in_the_session_and_checks_them() {
    setup("cookie");
    Route::post("/checkout", async |ctx: Context| {
        let coupon: Option<String> = ctx.session.pull("coupon")?;

        ctx.session.put("cart", [7, 9])?;
        ctx.response.send(json!({ "coupon": coupon }))
    })
    .middleware("session");

    TestRequest::new()
        .post("/checkout")
        .with_session(json!({ "coupon": "WELCOME10", "settings.theme": "dark" }))
        .await
        .assert_body_deep_equal(json!({ "coupon": "WELCOME10" }))
        .assert_session_missing("coupon")
        .assert_session_has("settings", json!({ "theme": "dark" }))
        .assert_session_present("cart")
        .assert_session_where("cart", |cart: Vec<u64>| cart == [7, 9]);
}

#[tokio::test]
async fn a_session_started_for_every_route_starts_once() {
    setup("cookie");
    Server::middleware(StartSession);
    routes();
    Route::get("/count", async |ctx: Context| {
        let count: u64 = ctx.session.get("count")?.unwrap_or_default();

        ctx.session.put("count", count + 1)?;
        ctx.response.send(json!({ "count": count + 1 }))
    });

    let request = TestRequest::new();

    request.get("/count").await;
    request
        .get("/count")
        .await
        .assert_body_deep_equal(json!({ "count": 2 }));

    // The session of the group is the same one.
    let response = request
        .post("/theme")
        .body(json!({ "theme": "dark" }))
        .await;
    let cookies = response.headers()["set-cookie"].as_array().unwrap().len();

    assert_eq!(cookies, 1);
    response.assert_session_has("count", 2);
}
