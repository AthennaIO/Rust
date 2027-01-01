//! The configuration of the server: the section `http`.

use std::path::PathBuf;
use std::time::Duration;

use athenna_config::prelude::*;

use crate::cookie::SameSite;
use crate::helmet::Csp;
use crate::static_files::{CacheHeaders, Dotfiles};

/// The configuration of the HTTP server, the section `http`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// let http = Config::get::<HttpConfig>();
///
/// assert_eq!(http.body_limit, 1024 * 1024);
/// ```
#[section("http")]
#[derive(Debug, Clone)]
pub struct HttpConfig {
    /// The address that `Server::listen()` listens on, from `HOST`.
    #[env("HOST", default = "0.0.0.0")]
    pub host: String,

    /// The port that `Server::listen()` listens on, from `PORT`. 0 takes a free one.
    #[env("PORT", default = 3000)]
    pub port: u16,

    /// The most characters of a parameter of a path. A longer one answers 414.
    #[default(100)]
    pub max_param_length: usize,

    /// The biggest body read into memory, in bytes, as a JSON, a form or a text. A bigger
    /// one answers 413. A route changes it with `.body_limit()`.
    #[default(1024 * 1024)]
    pub body_limit: usize,

    /// How long the middlewares and the method of a request may take. A slower request
    /// answers 503, and its method stops. `None` is no limit. A route changes it with
    /// `.timeout()`.
    #[default(Some(Duration::from_secs(30)))]
    pub timeout: Option<Duration>,

    /// How long a body may take for each 16 KB, on average, so a slow client cannot hold
    /// a connection. A slower body answers 408. `None` is no limit.
    #[default(Some(Duration::from_secs(60)))]
    pub body_timeout: Option<Duration>,

    /// The most headers of a request. More answer 431.
    #[default(100)]
    pub max_headers: usize,

    /// The biggest size of the headers of a request, in bytes. A bigger one answers 431.
    /// In HTTP/1, a size below 8 KB counts as 8 KB.
    #[default(16 * 1024)]
    pub max_header_size: usize,

    /// How long a client has to send the headers of a request, before the connection
    /// closes.
    #[default(Duration::from_secs(30))]
    pub header_timeout: Duration,

    /// How long `Server::close()` waits for the requests that are running, before it
    /// closes their connections.
    #[default(Duration::from_secs(10))]
    pub shutdown_timeout: Duration,

    /// The proxies whose `X-Forwarded-*` headers are believed: addresses, as `10.0.0.1`,
    /// networks, as `10.0.0.0/8`, or `*` for whichever one connects. A request that did not
    /// come through one of them has those headers removed, so `ip()` is the address of the
    /// connection.
    #[default]
    pub trusted_proxies: Vec<String>,

    /// The `X-Forwarded-*` headers that a trusted proxy may send. The others are removed,
    /// as `X-Forwarded-Host` when the proxy passes the one of the client along.
    #[default(vec![
        "X-Forwarded-For".to_string(),
        "X-Forwarded-Proto".to_string(),
        "X-Forwarded-Host".to_string(),
        "X-Forwarded-Port".to_string(),
    ])]
    pub trusted_forwarded_headers: Vec<String>,

    /// The hosts that the application answers, as `example.com`, `*.example.com` for its
    /// subdomains, or `*` for any. Without it, the host of `APP_URL` and its subdomains.
    /// Another host answers 400. The environments `local`, `development` and `test` answer
    /// any host.
    #[default]
    pub trusted_hosts: Vec<String>,

    /// The id of each request.
    pub request_id: HttpRequestId,

    /// Who may call the application from the JavaScript of another site.
    pub cors: HttpCors,

    /// The headers of security of each answer.
    pub helmet: HttpHelmet,

    /// How many requests each client may make.
    pub rate_limit: HttpRateLimit,

    /// The forms with files, `multipart/form-data`.
    pub uploads: HttpUploads,

    /// The attributes of the cookies that do not set their own, and the cookies that are
    /// not encrypted.
    pub cookies: HttpCookies,

    /// The sessions of the routes with the middleware `session`.
    pub session: HttpSession,

    /// The check of the signed URLs.
    pub signed_urls: HttpSignedUrls,

    /// The files of a folder, as `public/`, served when no route has the path.
    pub static_files: HttpStaticFiles,

    /// What the handler of errors writes to the log.
    pub logger: HttpLogger,

    /// Swagger UI and the OpenAPI document of the routes.
    pub swagger: HttpSwagger,
}

impl Default for HttpConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// assert_eq!(HttpConfig::default().max_param_length, 100);
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

/// Who may call the application from the JavaScript of another site, in `http.cors`.
///
/// A browser asks first, with a preflight `OPTIONS`, which is answered before the routes
/// and their middlewares. The other answers, errors too, receive the headers of CORS when
/// their origin is allowed. Without `origins` and `origin_patterns`, no other site may
/// call the application, and the requests `OPTIONS` reach the routes.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.cors.paths", vec!["/api/*"])?;
/// Config::set("http.cors.origins", vec!["https://app.example.com", "https://*.example.org"])?;
/// Config::set("http.cors.credentials", true)?;
///
/// assert_eq!(Config::get::<HttpConfig>().cors.methods, ["*"]);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpCors {
    /// Answer cross-origin requests.
    #[default(true)]
    pub enabled: bool,

    /// The paths that answer them, where `*` is any text, as `/api/*`. Without one, every
    /// path.
    #[default]
    pub paths: Vec<String>,

    /// The origins that may call the application: `*` for any, an origin, as
    /// `https://app.example.com`, or a pattern with `*`, as `https://*.example.com`.
    #[default]
    pub origins: Vec<String>,

    /// Regular expressions of other origins, as `https://pr-\d+\.preview\.example\.com`. Each one
    /// matches the whole origin.
    #[default]
    pub origin_patterns: Vec<String>,

    /// The methods they may use. `*` is the one that the browser asks for.
    #[default(vec!["*".to_string()])]
    pub methods: Vec<String>,

    /// The headers they may send. `*` is the ones that the browser asks for.
    #[default(vec!["*".to_string()])]
    pub allowed_headers: Vec<String>,

    /// The headers of the answers that their JavaScript may read.
    #[default]
    pub exposed_headers: Vec<String>,

    /// How long a browser keeps the answer of a preflight.
    #[default]
    pub max_age: Option<Duration>,

    /// Let the requests carry cookies. With it, `*` in `origins` answers with the origin of
    /// the request, as the browser refuses `*`, so any site may call the application with
    /// the cookies of its user: list the origins instead.
    #[default(false)]
    pub credentials: bool,
}

/// The headers of security of each answer, in `http.helmet`. Each one is a field, and
/// `None` turns it off. An error answer has them too.
///
/// A JSON has only the three that protect it, unless `all_answers` is on.
///
/// An answer that already has one of them keeps its own, and `.helmet()` of a route, a
/// group or a resource changes them for its routes.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.helmet.x_frame_options", "DENY")?;
/// Config::set("http.helmet.cross_origin_embedder_policy", "require-corp")?;
/// Config::set("http.helmet.strict_transport_security", None::<String>)?;
///
/// assert_eq!(Config::get::<HttpConfig>().helmet.referrer_policy.as_deref(), Some("no-referrer"));
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpHelmet {
    /// Send the headers.
    #[default(true)]
    pub enabled: bool,

    /// Send every header with a JSON too. Most of them only protect a page that the browser
    /// opens, so a JSON has only `Cross-Origin-Resource-Policy`, `Strict-Transport-Security`,
    /// `X-Content-Type-Options`, and the ones that its route or its method sets with
    /// `.helmet()`. Any other answer has all of them.
    #[default(false)]
    pub all_answers: bool,

    /// Where the page may load scripts, styles, images and the rest from.
    #[default(Some(Csp::new()))]
    pub content_security_policy: Option<Csp>,

    /// Put a new nonce of each answer in the `Content-Security-Policy`, as
    /// `ctx.response.csp_nonce()` gives it.
    #[default(false)]
    pub enable_csp_nonces: bool,

    /// `Cross-Origin-Embedder-Policy`: what a page may load from other sites.
    #[default]
    pub cross_origin_embedder_policy: Option<String>,

    /// `Cross-Origin-Opener-Policy`: which windows that the page opens share its process.
    #[default(Some("same-origin".to_string()))]
    pub cross_origin_opener_policy: Option<String>,

    /// `Cross-Origin-Resource-Policy`: which sites may load the answer.
    #[default(Some("same-origin".to_string()))]
    pub cross_origin_resource_policy: Option<String>,

    /// `Origin-Agent-Cluster`: keep the page in a process of its origin.
    #[default(Some("?1".to_string()))]
    pub origin_agent_cluster: Option<String>,

    /// `Referrer-Policy`: what the browser says of the page when it leaves it.
    #[default(Some("no-referrer".to_string()))]
    pub referrer_policy: Option<String>,

    /// `Strict-Transport-Security`: use only `https` for the site, for a year.
    #[default(Some("max-age=31536000; includeSubDomains".to_string()))]
    pub strict_transport_security: Option<String>,

    /// `X-Content-Type-Options`: trust the `Content-Type` of the answer.
    #[default(Some("nosniff".to_string()))]
    pub x_content_type_options: Option<String>,

    /// `X-DNS-Prefetch-Control`: resolve the links of the page before a click.
    #[default(Some("off".to_string()))]
    pub x_dns_prefetch_control: Option<String>,

    /// `X-Download-Options`: old browsers do not open a download in the site.
    #[default(Some("noopen".to_string()))]
    pub x_download_options: Option<String>,

    /// `X-Frame-Options`: which sites may show the page in a frame.
    #[default(Some("SAMEORIGIN".to_string()))]
    pub x_frame_options: Option<String>,

    /// `X-Permitted-Cross-Domain-Policies`: the files of policies of old plugins.
    #[default(Some("none".to_string()))]
    pub x_permitted_cross_domain_policies: Option<String>,

    /// `X-XSS-Protection`: turn off the old filter of browsers, which made pages unsafe.
    #[default(Some("0".to_string()))]
    pub x_xss_protection: Option<String>,
}

/// How many requests each client may make, in `http.rate_limit`. Past it, the request is
/// answered with a 429 and `Retry-After`.
///
/// With `global`, the limit counts the requests of every route without a limit of its
/// own, and of an URL without a route, before the global middlewares and before the body
/// is read. `.rate_limit()` of a route, a group or a resource gives its routes another
/// one, and [`Server::rate_limit()`](crate::Server::rate_limit) adds what a configuration
/// cannot have, as who it counts.
///
/// A client is its address, after `trusted_proxies`, or its network `/64` for IPv6.
/// Behind a proxy that is not trusted, every client is the proxy, and the limit is one
/// for the whole application.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.rate_limit.max", 300)?;
/// Config::set("http.rate_limit.time_window", 1.minutes())?;
/// Config::set("http.rate_limit.allow_list", vec!["10.0.0.0/8"])?;
/// Config::set("http.rate_limit.store", "redis")?;
///
/// assert_eq!(Config::get::<HttpConfig>().rate_limit.ban, None);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpRateLimit {
    /// Limit the requests.
    #[default(true)]
    pub enabled: bool,

    /// Limit every route without a limit of its own, and the URLs without a route.
    #[default(true)]
    pub global: bool,

    /// How many requests a client may make in each window.
    #[default(1000)]
    pub max: u64,

    /// How long a window lasts.
    #[default(Duration::from_secs(60))]
    pub time_window: Duration,

    /// Answer with a 403, instead of a 429, after this many requests past the limit.
    #[default]
    pub ban: Option<u64>,

    /// How many counters the memory keeps, when there is no `store`. The ones used least
    /// recently leave first.
    #[default(5000)]
    pub cache: usize,

    /// The store of the cache that keeps the counters, as `redis`, so every server shares
    /// them. It needs the feature `cache`. Without it, the memory of the process.
    #[default]
    pub store: Option<String>,

    /// The clients out of the limit: addresses, as `203.0.113.7`, networks, as
    /// `10.0.0.0/8`, or who a `.by()` counts.
    #[default]
    pub allow_list: Vec<String>,

    /// Start the window again with each request past the limit, so a client that keeps
    /// trying stays blocked.
    #[default(false)]
    pub continue_exceeding: bool,

    /// Double the time that a client is blocked with each request past the limit, up to
    /// a year.
    #[default(false)]
    pub exponential_backoff: bool,

    /// Name the headers as the draft of the IETF, `ratelimit-limit`, instead of
    /// `x-ratelimit-limit`.
    #[default(false)]
    pub enable_draft_spec: bool,

    /// The headers of an answer past the limit.
    pub add_headers: HttpRateLimitHeaders,

    /// The headers of an answer within the limit. `retry_after` is not sent there.
    pub add_headers_on_exceeding: HttpRateLimitHeaders,

    /// Let the request pass when the store of the counters fails, instead of failing it.
    #[default(false)]
    pub skip_on_error: bool,
}

/// The headers of the rate limit that an answer has, in `http.rate_limit.add_headers` and
/// `http.rate_limit.add_headers_on_exceeding`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.rate_limit.add_headers_on_exceeding.reset", false)?;
///
/// assert!(Config::get::<HttpConfig>().rate_limit.add_headers.retry_after);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpRateLimitHeaders {
    /// `x-ratelimit-limit`: how many requests the window has.
    #[default(true)]
    pub limit: bool,

    /// `x-ratelimit-remaining`: how many are left.
    #[default(true)]
    pub remaining: bool,

    /// `x-ratelimit-reset`: in how many seconds the window ends.
    #[default(true)]
    pub reset: bool,

    /// `retry-after`: in how many seconds the client may try again.
    #[default(true)]
    pub retry_after: bool,
}

/// The files of a folder, as `public/`, in `http.static_files`, served when no route has
/// the path: `public/build/app.js` answers `GET /public/build/app.js`.
///
/// A route that matches the path wins, also one with `*` as `/*`, and a file wins over
/// `Route::fallback()`. The global middlewares run for the files too. The answers have `ETag` and `Last-Modified`, so a
/// browser that has the file receives a 304, and `Range`, so a video plays from any point.
/// A link that leaves the folder is never followed, and a folder answers with its
/// `index.html`.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.static_files.prefix", "/")?;
/// Config::set(
///     "http.static_files.cache",
///     vec![("/build/*", CacheHeaders::new().public().max_age(365.days()).immutable())],
/// )?;
///
/// assert!(Config::get::<HttpConfig>().static_files.enabled);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpStaticFiles {
    /// Serve the files.
    #[default(true)]
    pub enabled: bool,

    /// The folder of the files. Without it, `Path::public()`.
    #[default]
    pub root: Option<PathBuf>,

    /// Where the files start in the URL: `/public` serves `public/app.js` at
    /// `/public/app.js`, and `/` at `/app.js`.
    #[default("/public".to_string())]
    pub prefix: String,

    /// What happens to a path with a part that starts with a dot, as `/.well-known/`.
    #[default]
    pub dotfiles: Dotfiles,

    /// The `Cache-Control` of the files whose path inside the folder matches a pattern,
    /// where `*` is any text, as `/build/*`. The first pattern that matches wins, and the
    /// other files have `public, max-age=0`.
    #[default]
    pub cache: Vec<(String, CacheHeaders)>,
}

/// The forms with files, `multipart/form-data`, in `http.uploads`. Each file goes to a
/// temporary file, not to memory, deleted at the end of its request.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.uploads.limit", 100.megabytes())?;
/// Config::set("http.uploads.dir", "storage/uploads")?;
///
/// assert!(Config::get::<HttpConfig>().uploads.enabled);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpUploads {
    /// Read the forms with files. Off, they answer 415.
    #[default(true)]
    pub enabled: bool,

    /// The folder of the temporary files. `None` is the one of the system.
    #[default]
    pub dir: Option<PathBuf>,

    /// The biggest form, with its files, in bytes. A bigger one answers 413. A route
    /// changes it with `.upload_limit()`.
    #[default(16 * 1024 * 1024)]
    pub limit: usize,

    /// The most files of a form. More answer 413.
    #[default(20)]
    pub max_files: usize,

    /// The most fields of a form, besides its files. More answer 413. Their texts, with
    /// their names, fit in the `body_limit` of the route.
    #[default(1000)]
    pub max_fields: usize,
}

/// The cookies, in `http.cookies`: the attributes of the ones that do not set their own,
/// and the names that are not encrypted. Every other cookie is encrypted with a key
/// derived from `APP_KEY`, so the browser neither reads nor changes it.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// // A script of the page reads the theme before it renders.
/// Config::set("http.cookies.plain", ["theme"])?;
///
/// assert!(Config::get::<HttpConfig>().cookies.http_only);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpCookies {
    /// The paths that receive a cookie, `Path`.
    #[default("/".to_string())]
    pub path: String,

    /// The domain that receives a cookie, `Domain`, from `SESSION_DOMAIN`, as
    /// `example.com` for its subdomains too. `None` is only the host of the request.
    #[env("SESSION_DOMAIN")]
    pub domain: Option<String>,

    /// Send the cookies only over HTTPS, `Secure`, from `SESSION_SECURE_COOKIE`. `None` is
    /// when `APP_URL` starts with `https://`.
    #[env("SESSION_SECURE_COOKIE")]
    pub secure: Option<bool>,

    /// When the browser sends a cookie with the requests of other sites, `SameSite`, from
    /// `SESSION_SAME_SITE`.
    #[env("SESSION_SAME_SITE", default = SameSite::Lax)]
    pub same_site: SameSite,

    /// Hide the cookies from the JavaScript of the page, `HttpOnly`.
    #[default(true)]
    pub http_only: bool,

    /// The cookies that are not encrypted, read and written as they are, as one that a
    /// script of the page reads. The browser may change them, so their values are never
    /// trusted.
    #[default]
    pub plain: Vec<String>,
}

/// The sessions, in `http.session`, of the routes with the middleware `session`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.session.driver", "file")?;
/// Config::set("http.session.lifetime", 30)?;
///
/// assert!(!Config::get::<HttpConfig>().session.encrypt);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpSession {
    /// Where the sessions are kept, from `SESSION_DRIVER`: `cookie`, in the cookie
    /// itself, encrypted, `memory`, in the process, as for the tests, `file`, in
    /// `dir`, `cache`, in a store of `cache`, as Redis, with the feature `cache`, or the
    /// name of a store of [`Server::session_store()`](crate::Server::session_store).
    #[env("SESSION_DRIVER", default = "cookie")]
    pub driver: String,

    /// The minutes a session lives without a request, from `SESSION_LIFETIME`.
    #[env("SESSION_LIFETIME", default = 120)]
    pub lifetime: u64,

    /// End the session when the browser closes, from `SESSION_EXPIRE_ON_CLOSE`: its
    /// cookie has no time.
    #[env("SESSION_EXPIRE_ON_CLOSE", default = false)]
    pub expire_on_close: bool,

    /// Encrypt the sessions of a store of the server too, from `SESSION_ENCRYPT`. The
    /// ones of `cookie` are always encrypted.
    #[env("SESSION_ENCRYPT", default = false)]
    pub encrypt: bool,

    /// The name of the cookie, from `SESSION_COOKIE`. `None` is the name of the
    /// application in lower case with `_session`, as `athenna_session`.
    #[env("SESSION_COOKIE")]
    pub cookie: Option<String>,

    /// The folder of `file`. `None` is `storage/framework/sessions`.
    #[default]
    pub dir: Option<PathBuf>,

    /// The store of `cache`, from `SESSION_STORE`. `None` is the default store. One of
    /// its own keeps the sessions when the cache is emptied.
    #[env("SESSION_STORE")]
    pub store: Option<String>,

    /// The chances of a request to delete the old sessions of `memory`, `file` or a store
    /// of the project, as 2 in 100.
    #[default((2, 100))]
    pub lottery: (u32, u32),

    /// The fields that never go back to a form that failed its validation, with dots for
    /// a field inside another, as `card.number`, and `*` for any item of a list, as
    /// `cards.*.cvc`. A field whose name has `password`, a `Password` of a
    /// `RouteSchema`, a file and `_token` never go.
    #[default]
    pub dont_flash: Vec<String>,
}

/// The check of the signed URLs, in `http.signed_urls`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.signed_urls.ignore", ["utm_source", "fbclid"])?;
///
/// assert_eq!(Config::get::<HttpConfig>().signed_urls.ignore.len(), 2);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpSignedUrls {
    /// The names of the query that no signature covers, as the ones that mail clients
    /// add, from `APP_SIGNED_URL_IGNORE`, separated by commas. Anybody may change them,
    /// so never trust their values.
    #[env("APP_SIGNED_URL_IGNORE", default = Vec::new())]
    pub ignore: Vec<String>,
}

/// The id of each request, in `http.request_id`. It is in the span `request`, so every log
/// of the request has it.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.request_id.header", "X-Correlation-Id")?;
///
/// assert!(Config::get::<HttpConfig>().request_id.echo);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpRequestId {
    /// The header of the id.
    #[default("X-Request-Id".to_string())]
    pub header: String,

    /// Send the id in the header of each answer, so a client that reports an error can
    /// say which request it was. An answer that already has the header keeps its own.
    #[default(true)]
    pub echo: bool,

    /// Keep the id that a trusted proxy of `http.trusted_proxies` sends in the header, of
    /// 1 to 128 visible characters. Any other request receives a new UUID.
    #[default(true)]
    pub use_header: bool,
}

/// The log of each request and what the handler of errors writes to the log, in
/// `http.logger`.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.logger.ignore_statuses", vec![404])?;
/// Config::set("http.logger.ignore_paths", vec!["/health", "/public/*"])?;
///
/// assert_eq!(Config::get::<HttpConfig>().logger.ignore_statuses, [404]);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpLogger {
    /// Write each request to the log, after its answer.
    #[env("LOG_HTTP", default = true)]
    pub enabled: bool,

    /// The channel of the log of each request. Without it in `logging.channels`, the
    /// request goes to the console.
    #[default("request".to_string())]
    pub channel: String,

    /// The paths that are not written to the log, where `*` is any text, as `/health` or
    /// `/public/*`. `["*"]` writes none.
    #[default]
    pub ignore_paths: Vec<String>,

    /// The codes of the errors that are not written to the log, as `E_NOT_FOUND_ERROR`.
    #[default]
    pub ignore_codes: Vec<String>,

    /// The statuses of the errors that are not written to the log, as 404.
    #[default]
    pub ignore_statuses: Vec<u16>,
}

/// Swagger UI and the OpenAPI document of the routes, in `http.swagger`. They need the
/// feature `swagger`.
///
/// With it, `route_prefix` answers the page of Swagger UI, `{route_prefix}/json` the
/// document, and `{route_prefix}/yaml` the document in YAML with the feature `yaml`. A
/// route of the project at one of these paths wins.
///
/// # Examples
///
/// ```
/// use athenna_config::prelude::*;
/// use athenna_http::prelude::*;
///
/// Config::set("http.swagger.route_prefix", "/api/docs")?;
///
/// assert!(Config::get::<HttpConfig>().swagger.enabled);
/// # Ok::<(), athenna_common::Exception>(())
/// ```
#[section(nested)]
#[derive(Debug, Clone)]
pub struct HttpSwagger {
    /// Answer Swagger UI and the document.
    #[default(true)]
    pub enabled: bool,

    /// The path of the page of Swagger UI.
    #[default("/docs".to_string())]
    pub route_prefix: String,

    /// Send a `Content-Security-Policy` with the answers of Swagger UI, that only lets in
    /// its own files. Without it, they have the one of `http.helmet`.
    #[default(true)]
    pub static_csp: bool,
}
