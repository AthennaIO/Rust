//! The session of a user: values kept among requests, as who is logged in or a message
//! for the next page.

pub(crate) mod changes;
pub(crate) mod store;
mod stores;

use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use athenna_common::{Exception, Json, Result, Value};
use athenna_config::{App, Config};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use self::store::{AnyStore, Identity, Write};
use crate::config::{HttpConfig, HttpSession};
use crate::context::Context;
use crate::cookie::Cookie;
use crate::middleware::Middleware;

/// The text of HKDF of the key of the sessions of `http.session.encrypt`.
const INFO: &str = "athenna:http:v1:session";

/// The key of what the user typed in a form that failed its validation.
pub(crate) const OLD_INPUT: &str = "_old_input";

/// The key of the errors of a form that failed its validation.
pub(crate) const ERRORS: &str = "errors";

/// The size of the id of a session and of its token of CSRF.
const ID_LENGTH: usize = 40;

/// The session of the request, in `ctx.session`, started by the middleware `session`.
///
/// It keeps values among the requests of a user, by name, with dots for a value inside
/// another, as `settings.theme`. Each method fails with a 500 on a route without the
/// middleware `session`, which says how to give it one.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn store(ctx: Context) -> Result<Response> {
///     let theme: Option<String> = ctx.session.get("theme")?;
///
///     ctx.session.put("theme", "dark")?;
///     ctx.session.flash("status", "Saved!")?;
///
///     ctx.response.send(json!({ "before": theme }))
/// }
///
/// Route::post("/settings", store).middleware("session");
/// ```
#[derive(Clone, Default)]
pub struct Session {
    state: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    started: Option<Box<Started>>,
    /// What a test gave with `.with_session()`, put in the session when it starts.
    seed: Option<Box<Value>>,
    /// The session after it was saved, for the asserts of a test.
    saved: Option<Box<Value>>,
    /// The request went back to the page before, so it is not a page to go back to.
    went_back: bool,
    /// The session was saved before the answer went out, so a change would be lost.
    closed: bool,
    /// What a WebSocket still reads after the session was saved.
    kept: Option<Box<Payload>>,
}

/// A session of a request.
struct Started {
    payload: Payload,
    /// The id that the store had when the request began, for `Write::Existing`.
    stored: Option<String>,
    /// The ids that `regenerate()` left, destroyed when the session is saved.
    left: Vec<String>,
    /// `flush()` was called, as in a logout.
    ended: bool,
}

/// What a store keeps of a session. No `Debug`: it has the values and the token.
#[derive(Clone, Serialize, Deserialize)]
struct Payload {
    id: String,
    data: Value,
    token: String,
    #[serde(default)]
    flash: Flash,
    #[serde(default)]
    previous_url: Option<String>,
    /// The seconds since 1970 of its last request.
    #[serde(default)]
    last_activity: u64,
}

/// The names of the flashed values: the new ones last until the end of the next request,
/// the old ones until the end of this one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Flash {
    new: Vec<String>,
    old: Vec<String>,
}

impl Debug for Session {
    /// Only if it started, never its values.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Session")
            .field("started", &self.lock().started.is_some())
            .finish_non_exhaustive()
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run with the session, or fail on a route without one.
    fn with<T>(&self, run: impl FnOnce(&mut Started) -> T) -> Result<T> {
        let mut inner = self.lock();
        let closed = inner.closed;
        let started = inner.started.as_mut().ok_or_else(|| match closed {
            true => Exception::new(
                "The session was already saved, before the answer went out. Read and \
                 change it in the method, before a stream begins.",
            )
            .code("E_SESSION_SAVED"),
            false => Exception::new(
                "The route has no session. Give it the middleware `session`, as \
                 `.middleware(\"session\")`.",
            )
            .code("E_NO_SESSION"),
        })?;

        Ok(run(started))
    }

    /// Read the session, also in a WebSocket, which begins after it was saved.
    fn read<T>(&self, run: impl FnOnce(&Payload) -> T) -> Result<T> {
        if let Some(kept) = &self.lock().kept {
            return Ok(run(kept));
        }

        self.with(|session| run(&session.payload))
    }

    /// Read a value and turn it into the type. `None` when it is missing, or of another
    /// type.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let locale: String = ctx.session.get("settings.locale")?.unwrap_or_else(|| "en".into());
    ///
    ///     ctx.response.send(json!({ "locale": locale }))
    /// }
    /// ```
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.read(|payload| {
            Json::get(&payload.data, key)
                .and_then(|value| serde_json::from_value(value.clone()).ok())
        })
    }

    /// Tell if a value is there and is not `null`.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "configured": ctx.session.has("settings")? }))
    /// }
    /// ```
    pub fn has(&self, key: &str) -> Result<bool> {
        self.read(|payload| Json::get(&payload.data, key).is_some_and(|value| !value.is_null()))
    }

    /// Tell if a value is there, even `null`.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "asked": ctx.session.exists("settings")? }))
    /// }
    /// ```
    pub fn exists(&self, key: &str) -> Result<bool> {
        self.read(|payload| Json::get(&payload.data, key).is_some())
    }

    /// Read a value and remove it from the session.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn checkout(ctx: Context) -> Result<Response> {
    ///     let coupon: Option<String> = ctx.session.pull("coupon")?;
    ///
    ///     ctx.response.send(json!({ "coupon": coupon }))
    /// }
    /// ```
    pub fn pull<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let value = self.get(key)?;

        self.forget(key)?;

        Ok(value)
    }

    /// Every value of the session, as a JSON object.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(ctx.session.all()?)
    /// }
    /// ```
    pub fn all(&self) -> Result<Value> {
        self.read(|payload| payload.data.clone())
    }

    /// Keep a value, with dots for a value inside another, as `settings.theme`.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the value cannot be
    /// JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn update(ctx: Context) -> Result<Response> {
    ///     ctx.session.put("settings.theme", "dark")?;
    ///     ctx.session.put("settings.locale", "pt-BR")?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn put(&self, key: &str, value: impl Serialize) -> Result<()> {
        let value = to_value(value)?;

        self.with(|session| Json::set(&mut session.payload.data, key, value))
    }

    /// Keep a value for this request and the next one, as a message after a redirect.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the value cannot be
    /// JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn store(ctx: Context) -> Result<Response> {
    ///     ctx.session.flash("status", "Post published!")?;
    ///
    ///     ctx.response.redirect_to("/posts")
    /// }
    /// ```
    pub fn flash(&self, key: &str, value: impl Serialize) -> Result<()> {
        let value = to_value(value)?;

        self.with(|session| {
            let flash = &mut session.payload.flash;

            Json::set(&mut session.payload.data, key, value);
            flash.old.retain(|old| old != key);

            if !flash.new.iter().any(|new| new == key) {
                flash.new.push(key.to_string());
            }
        })
    }

    /// Keep a value only for this request, as one that [`flash()`](Self::flash) gave a
    /// request ago.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the value cannot be
    /// JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.session.now("status", "Showing the draft.")?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn now(&self, key: &str, value: impl Serialize) -> Result<()> {
        let value = to_value(value)?;

        self.with(|session| {
            let flash = &mut session.payload.flash;

            Json::set(&mut session.payload.data, key, value);
            flash.new.retain(|new| new != key);

            if !flash.old.iter().any(|old| old == key) {
                flash.old.push(key.to_string());
            }
        })
    }

    /// Keep every flashed value for one more request.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn preview(ctx: Context) -> Result<Response> {
    ///     ctx.session.reflash()?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn reflash(&self) -> Result<()> {
        self.with(|session| {
            let flash = &mut session.payload.flash;
            let old = std::mem::take(&mut flash.old);

            for key in old {
                if !flash.new.contains(&key) {
                    flash.new.push(key);
                }
            }
        })
    }

    /// Keep some flashed values for one more request.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn preview(ctx: Context) -> Result<Response> {
    ///     ctx.session.keep(["status", "error"])?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn keep<K: AsRef<str>>(&self, keys: impl IntoIterator<Item = K>) -> Result<()> {
        let keys: Vec<String> = keys
            .into_iter()
            .map(|key| key.as_ref().to_string())
            .collect();

        self.with(|session| {
            let flash = &mut session.payload.flash;

            flash.old.retain(|old| !keys.contains(old));

            for key in keys {
                if !flash.new.contains(&key) {
                    flash.new.push(key);
                }
            }
        })
    }

    /// Remove a value.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn remove(ctx: Context) -> Result<Response> {
    ///     ctx.session.forget("coupon")?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn forget(&self, key: &str) -> Result<()> {
        self.with(|session| forget(&mut session.payload.data, key))
    }

    /// Remove every value. The token of CSRF stays, so a form that the user has open still
    /// works.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn reset(ctx: Context) -> Result<Response> {
    ///     ctx.session.flush()?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn flush(&self) -> Result<()> {
        self.with(|session| {
            session.payload.data = Value::Object(serde_json::Map::new());
            session.payload.flash = Flash::default();
            session.ended = true;
        })
    }

    /// Give the session a new id, keeping its values, and a new token of CSRF. A login
    /// calls it, so an id that an attacker planted before is worth nothing after it.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the system gives no
    /// random bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn login(ctx: Context) -> Result<Response> {
    ///     // Check the password...
    ///     ctx.session.regenerate()?;
    ///     ctx.session.put("user_id", 7)?;
    ///
    ///     ctx.response.redirect_to("/dashboard")
    /// }
    /// ```
    pub fn regenerate(&self) -> Result<()> {
        let id = random_text()?;
        let token = random_text()?;

        self.with(|session| {
            let old = std::mem::replace(&mut session.payload.id, id);

            session.left.push(old);
            session.payload.token = token;
        })
    }

    /// Remove every value and give the session a new id and a new token, as a logout. With
    /// a store of the server, the old id stops working at once.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the system gives no
    /// random bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn logout(ctx: Context) -> Result<Response> {
    ///     ctx.session.invalidate()?;
    ///
    ///     ctx.response.redirect_to("/")
    /// }
    /// ```
    pub fn invalidate(&self) -> Result<()> {
        self.flush()?;
        self.regenerate()
    }

    /// Give the session a new token of CSRF, keeping its id.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`, or when the system gives no
    /// random bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn rotate(ctx: Context) -> Result<Response> {
    ///     ctx.session.regenerate_token()?;
    ///
    ///     ctx.response.send(())
    /// }
    /// ```
    pub fn regenerate_token(&self) -> Result<()> {
        let token = random_text()?;

        self.with(|session| session.payload.token = token)
    }

    /// The id of the session.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     let id = ctx.session.id()?;
    ///
    ///     ctx.response.send(json!({ "length": id.len() }))
    /// }
    /// ```
    pub fn id(&self) -> Result<String> {
        self.read(|payload| payload.id.clone())
    }

    /// The token of CSRF of the session, that a form sends in the field `_token`.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn form(ctx: Context) -> Result<Response> {
    ///     let token = ctx.session.token()?;
    ///
    ///     ctx.response.html(format!(r#"<input type="hidden" name="_token" value="{token}">"#))
    /// }
    /// ```
    pub fn token(&self) -> Result<String> {
        self.with(|session| session.payload.token.clone())
    }

    /// The URL of the last page that the user saw: a `GET` that answered below 400, not of
    /// a script nor a prefetch, and that did not go back to the page before it.
    ///
    /// # Errors
    ///
    /// A 500 on a route without the middleware `session`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// async fn show(ctx: Context) -> Result<Response> {
    ///     ctx.response.send(json!({ "previous": ctx.session.previous_url()? }))
    /// }
    /// ```
    pub fn previous_url(&self) -> Result<Option<String>> {
        self.with(|session| session.payload.previous_url.clone())
    }

    /// What the user typed in the form that failed its validation, as a type.
    pub(crate) fn old<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.get(&format!("{OLD_INPUT}.{key}"))
    }

    /// Tell the session that the request went back to the page before, so it never
    /// becomes the page to go back to, and two of them never send the user to each other.
    pub(crate) fn went_back(&self) {
        self.lock().went_back = true;
    }

    /// Tell if the middleware `session` started it.
    pub(crate) fn is_started(&self) -> bool {
        self.lock().started.is_some()
    }

    /// A session with the values of a test, put in it when it starts.
    #[cfg(feature = "testing")]
    pub(crate) fn seeded(seed: Option<Value>) -> Self {
        let session = Self::default();

        session.lock().seed = seed.map(Box::new);

        session
    }

    /// The values of the session after it was saved, for the asserts of a test.
    #[cfg(feature = "testing")]
    pub(crate) fn saved(&self) -> Option<Value> {
        self.lock().saved.as_deref().cloned()
    }
}

/// Starts the session of the request and saves it after the method, also when the method
/// failed. It is the middleware `session`, and it does nothing in a request that already
/// has one, as a route of a group that has it.
///
/// The session lives in a cookie, encrypted, or in the store of `http.session.driver`,
/// with only its id in the cookie.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_http::prelude::*;
///
/// // Every route has a session.
/// Server::middleware(StartSession);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct StartSession;

impl Middleware for StartSession {
    async fn handle(&self, ctx: Context) -> Result<()> {
        if ctx.session.is_started() {
            return Ok(());
        }

        let config = Config::get::<HttpConfig>().session.clone();
        let name = cookie_name(&config);

        if Config::get::<HttpConfig>().cookies.plain.contains(&name) {
            return Err(Exception::new(format!(
                "The cookie of the session, `{name}`, cannot be in `http.cookies.plain`."
            )));
        }

        let store = store(&config)?;
        let started = load(&ctx, &config, &name, store.as_deref()).await?;

        {
            let mut inner = ctx.session.lock();

            inner.started = Some(Box::new(started));

            if let Some(seed) = inner.seed.take()
                && let (Value::Object(seed), Some(started)) = (*seed, inner.started.as_mut())
            {
                for (key, value) in seed {
                    Json::set(&mut started.payload.data, &key, value);
                }
            }
        }

        ctx.next().await;

        save(&ctx, &config, &name, store).await
    }
}

/// The name of the cookie: `http.session.cookie`, or the name of the application in
/// lower case with `_session`, as `athenna_session`.
fn cookie_name(config: &HttpSession) -> String {
    if let Some(name) = &config.cookie {
        return name.clone();
    }

    let app = Config::get::<App>().name.to_lowercase();
    let mut name = String::new();

    for char in app.chars() {
        if char.is_ascii_alphanumeric() {
            name.push(char);
        } else if !name.ends_with('_') && !name.is_empty() {
            name.push('_');
        }
    }

    format!("{}_session", name.trim_end_matches('_'))
        .trim_start_matches('_')
        .to_string()
}

/// The store of `http.session.driver`. `None` is `cookie`.
fn store(config: &HttpSession) -> Result<Option<Arc<dyn AnyStore>>> {
    if let Some(store) = store::of_project(&config.driver) {
        return Ok(Some(store));
    }

    match config.driver.as_str() {
        "cookie" => Ok(None),
        "memory" => Ok(Some(Arc::new(stores::MemoryStore))),
        "file" => Ok(Some(Arc::new(stores::FileStore {
            dir: config.dir.clone(),
        }))),
        #[cfg(feature = "cache")]
        "cache" => Ok(Some(Arc::new(stores::CacheStore {
            store: config.store.clone(),
        }))),
        #[cfg(not(feature = "cache"))]
        "cache" => Err(Exception::new(
            "The sessions of the driver `cache` need the feature `cache` of athenna-http.",
        )),
        other => Err(Exception::new(format!(
            "The driver of sessions `{other}` does not exist: give a store with \
             `Server::session_store(\"{other}\", store)`."
        ))),
    }
}

/// How long a session lives without a request.
fn lifetime(config: &HttpSession) -> Duration {
    Duration::from_secs(config.lifetime.saturating_mul(60))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// The session of the request: the one of its cookie, or a new one.
async fn load(
    ctx: &Context,
    config: &HttpSession,
    name: &str,
    store: Option<&dyn AnyStore>,
) -> Result<Started> {
    let cookie = ctx.request.cookie(name);
    let lifetime = lifetime(config);
    let found = match (store, cookie) {
        (_, None) => None,
        (None, Some(cookie)) => serde_json::from_str::<Payload>(&cookie).ok(),
        (Some(store), Some(id)) if is_id(&id) => match store.read(&id, lifetime).await? {
            Some(text) => read_payload(config, &id, &text).filter(|payload| payload.id == id),
            None => None,
        },
        (Some(_), Some(_)) => None,
    };
    let alive = found.filter(|payload| {
        is_id(&payload.id)
            && payload.data.is_object()
            && now().saturating_sub(payload.last_activity) <= lifetime.as_secs()
    });

    Ok(match alive {
        Some(payload) => Started {
            stored: store.map(|_| payload.id.clone()),
            payload,
            left: Vec::new(),
            ended: false,
        },
        None => Started {
            payload: Payload {
                id: random_text()?,
                data: Value::Object(serde_json::Map::new()),
                token: random_text()?,
                flash: Flash::default(),
                previous_url: None,
                last_activity: now(),
            },
            stored: None,
            left: Vec::new(),
            ended: false,
        },
    })
}

/// The payload of a store, decrypted with `http.session.encrypt`.
fn read_payload(config: &HttpSession, id: &str, text: &str) -> Option<Payload> {
    if config.encrypt {
        let bytes = athenna_crypt::framework::open(INFO, id.as_bytes(), text).ok()?;

        return serde_json::from_slice(&bytes).ok();
    }

    serde_json::from_str(text).ok()
}

/// Save the session after the method, and give its cookie.
async fn save(
    ctx: &Context,
    config: &HttpSession,
    name: &str,
    store: Option<Arc<dyn AnyStore>>,
) -> Result<()> {
    // A page to go back to: a `GET` that worked, not of a script nor a prefetch, and that
    // did not go back itself.
    let is_upgrade = ctx.response.status_code() == 101;
    let is_page = ctx.request.method() == "GET"
        && ctx.response.status_code() < 400
        && !is_upgrade
        && !ctx.session.lock().went_back
        && !ctx
            .request
            .header("x-requested-with")
            .is_some_and(|value| value.eq_ignore_ascii_case("XMLHttpRequest"))
        && !["purpose", "sec-purpose"].iter().any(|header| {
            ctx.request
                .header(header)
                .is_some_and(|value| value.contains("prefetch"))
        });
    let url = ctx.request.original_host_url();
    let Some(started) = ({
        let mut inner = ctx.session.lock();
        let started = inner.started.take();

        inner.closed |= started.is_some();
        started
    }) else {
        return Ok(());
    };
    let Started {
        mut payload,
        stored,
        left,
        ended,
    } = *started;

    // The values flashed a request ago go away, and the new ones last one more.
    for key in std::mem::take(&mut payload.flash.old) {
        forget(&mut payload.data, &key);
    }

    payload.flash.old = std::mem::take(&mut payload.flash.new);

    if is_page {
        payload.previous_url = Some(url);
    }

    payload.last_activity = now();

    let lifetime = lifetime(config);

    // In the cookie, what the user typed in a form that failed may not fit: it goes
    // away, and the errors stay.
    // The keys flashed in this request are the old ones now.
    if store.is_none()
        && payload.flash.old.iter().any(|key| key == OLD_INPUT)
        && !fits(config, name, &payload, lifetime)?
    {
        forget(&mut payload.data, OLD_INPUT);
        payload.flash.old.retain(|key| key != OLD_INPUT);
    }

    let text = serde_json::to_string(&payload)
        .map_err(|error| Exception::new(format!("The session could not be saved: {error}")))?;
    let value = match &store {
        None => text,
        Some(store) => {
            let identity = Identity {
                ip: ctx.request.ip(),
                user_agent: ctx
                    .request
                    .header("user-agent")
                    .map(|agent| agent.chars().take(500).collect()),
            };
            let kept = match config.encrypt {
                true => athenna_crypt::framework::seal(
                    INFO,
                    payload.id.as_bytes(),
                    None,
                    text.as_bytes(),
                )?,
                false => text,
            };
            let write = match stored.as_deref() == Some(payload.id.as_str()) {
                true => Write::Existing,
                false => Write::New,
            };

            for old in &left {
                if stored.as_deref() == Some(old.as_str()) {
                    store.destroy(old).await?;
                }
            }

            store
                .write(&payload.id, kept, lifetime, &identity, write)
                .await?;
            collect_garbage(config, Arc::clone(store), lifetime);

            payload.id.clone()
        }
    };
    ctx.response
        .cookie(cookie_of(config, name, value, lifetime));

    // Only now: a browser that connects again before it would still find the old session.
    let told = changes::tell(&payload.id, &left, ended);

    {
        let mut inner = ctx.session.lock();

        if is_upgrade {
            inner.kept = Some(Box::new(payload.clone()));
        }

        inner.saved = Some(Box::new(payload.data));
    }

    // The logout worked, so its answer stays.
    if let Err(error) = told {
        crate::dispatch::report(ctx.clone(), error).await;
    }

    Ok(())
}

/// The cookie of the session.
fn cookie_of(config: &HttpSession, name: &str, value: String, lifetime: Duration) -> Cookie {
    let cookie = Cookie::new(name, value).http_only(true);

    match config.expire_on_close {
        true => cookie,
        false => cookie.max_age(lifetime),
    }
}

/// Tell if the session fits in its cookie, for the driver `cookie`.
fn fits(config: &HttpSession, name: &str, payload: &Payload, lifetime: Duration) -> Result<bool> {
    let text = serde_json::to_string(payload)
        .map_err(|error| Exception::new(format!("The session could not be saved: {error}")))?;

    Ok(!cookie_of(config, name, text, lifetime)
        .written()
        .is_err_and(|error| error.code == "E_COOKIE_TOO_BIG"))
}

/// Delete the old sessions in a task of its own, on some requests, as the lottery of
/// `http.session.lottery` says.
fn collect_garbage(config: &HttpSession, store: Arc<dyn AnyStore>, lifetime: Duration) {
    let (chances, out_of) = config.lottery;

    if out_of == 0 || chances == 0 {
        return;
    }

    let mut bytes = [0; 4];

    if athenna_crypt::framework::random(&mut bytes).is_err()
        || u32::from_le_bytes(bytes) % out_of >= chances
    {
        return;
    }

    tokio::spawn(async move {
        if let Err(error) = store.collect_garbage(lifetime).await {
            athenna_logger::Log::channel_or_vanilla("exception").error(error.to_log());
        }
    });
}

/// Remove a value by its path, as `settings.theme`.
fn forget(data: &mut Value, key: &str) {
    let (parent, last) = match key.rsplit_once('.') {
        Some((parent, last)) => (Some(parent), last),
        None => (None, key),
    };
    let target = match parent {
        Some(parent) => json_get_mut(data, parent),
        None => Some(data),
    };

    if let Some(Value::Object(map)) = target {
        map.shift_remove(last);
    }
}

fn json_get_mut<'a>(value: &'a mut Value, path: &str) -> Option<&'a mut Value> {
    path.split('.')
        .try_fold(value, |value, part| value.as_object_mut()?.get_mut(part))
}

fn to_value(value: impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| {
        Exception::new(format!("The value cannot be kept in the session: {error}"))
    })
}

/// Tell if a text is an id of a session: 40 letters and digits.
fn is_id(text: &str) -> bool {
    text.len() == ID_LENGTH && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// 40 random letters and digits, for an id or a token.
pub(crate) fn random_text() -> Result<String> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

    let mut text = String::with_capacity(ID_LENGTH);

    while text.len() < ID_LENGTH {
        let mut bytes = [0; 64];

        athenna_crypt::framework::random(&mut bytes)?;

        // 248 is the biggest multiple of 62 in a byte, so each letter is as likely.
        for byte in bytes.into_iter().filter(|byte| *byte < 248) {
            if text.len() == ID_LENGTH {
                break;
            }

            text.push(char::from(ALPHABET[usize::from(byte % 62)]));
        }
    }

    Ok(text)
}

/// Give a store of the project a name, for `http.session.driver`.
pub(crate) fn extend(name: &str, store: impl store::SessionStore) {
    store::extend(name, store);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{forget, is_id, random_text};

    #[test]
    fn an_id_is_40_letters_and_digits() {
        let id = random_text().unwrap();

        assert!(is_id(&id), "{id}");
        assert_ne!(id, random_text().unwrap());
        assert!(!is_id("../../etc/passwd"));
        assert!(!is_id(&"a".repeat(41)));
    }

    #[test]
    fn a_value_inside_another_is_forgotten_by_its_path() {
        let mut data = json!({ "settings": { "theme": "dark", "locale": "en" }, "coupon": "A" });

        forget(&mut data, "settings.theme");
        forget(&mut data, "coupon");
        forget(&mut data, "missing.key");

        assert_eq!(data, json!({ "settings": { "locale": "en" } }));
    }
}
