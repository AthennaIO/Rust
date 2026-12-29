//! The configuration of the server: the section `http`.

use std::time::Duration;

use athenna_config::prelude::*;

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

    /// The biggest body, in bytes. A bigger one answers 413.
    #[default(1024 * 1024)]
    pub body_limit: usize,

    /// The most headers of a request. More answer 431.
    #[default(100)]
    pub max_headers: usize,

    /// The biggest size of the headers of a request, in bytes. A bigger one answers 431.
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
    /// its own files.
    #[default(true)]
    pub static_csp: bool,
}
