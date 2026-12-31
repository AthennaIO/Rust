//! The protection against requests that other sites forge, CSRF.

use athenna_common::{Exception, Result, Value};
use athenna_config::Config;

use crate::config::HttpConfig;
use crate::context::Context;
use crate::cookie::Cookie;
use crate::exceptions::ForbiddenException;
use crate::middleware::Middleware;
use crate::schema::Part;

/// The cookie with the token, that Axios sends back in `X-XSRF-TOKEN`.
const COOKIE: &str = "XSRF-TOKEN";

/// Refuses the requests that another site makes the browser of a user send, as a form of
/// that site that posts to the application with the cookies of the user. It is the
/// middleware `csrf`, after the middleware `session`.
///
/// `GET`, `HEAD` and `OPTIONS` pass, so they must never change data, and so does a request
/// whose `Sec-Fetch-Site` says that it comes from the application itself, as modern
/// browsers send over HTTPS. The others need the token of the session, in the field
/// `_token` of a form, in the header `X-CSRF-TOKEN`, or in `X-XSRF-TOKEN`, which Axios
/// sends from the cookie `XSRF-TOKEN` that this middleware gives. Without it, a 403 with
/// `X-CSRF-Error: token-mismatch`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// Route::group(|| {
///     Route::post("/profile", async |ctx: Context| ctx.response.send(()));
/// })
/// .middleware("session")
/// .middleware("csrf");
///
/// // Every route, but the webhooks, which carry a signature of their own.
/// Server::middleware(StartSession);
/// Server::middleware(PreventRequestForgery::new().except(["/webhooks/*"]));
/// ```
#[derive(Debug, Clone, Default)]
pub struct PreventRequestForgery {
    except: Vec<String>,
    same_site: bool,
}

impl PreventRequestForgery {
    /// The protection of every route, as the middleware `csrf`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let csrf = PreventRequestForgery::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Leave out the paths that match a pattern, where `*` is any text, as
    /// `/stripe/*` for every path under `/stripe`, as webhooks that check a signature of
    /// their own.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let csrf = PreventRequestForgery::new().except(["/stripe/*", "/webhooks/*"]);
    /// ```
    pub fn except<P: Into<String>>(mut self, patterns: impl IntoIterator<Item = P>) -> Self {
        self.except.extend(patterns.into_iter().map(|pattern| {
            let pattern: String = pattern.into();

            format!("/{}", pattern.trim_start_matches('/'))
        }));
        self
    }

    /// Let the requests of the other subdomains of the site through without a token, as a
    /// form of `dashboard.example.com` that posts to `example.com`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let csrf = PreventRequestForgery::new().allow_same_site();
    /// ```
    pub fn allow_same_site(mut self) -> Self {
        self.same_site = true;
        self
    }

    /// Tell if the request passes without a token.
    fn passes(&self, ctx: &Context) -> bool {
        let path = ctx.request.base_url();

        if matches!(ctx.request.method(), "GET" | "HEAD" | "OPTIONS")
            || self
                .except
                .iter()
                .any(|pattern| crate::dispatch::matches_pattern(pattern, path))
        {
            return true;
        }

        match ctx.request.header("sec-fetch-site") {
            Some("same-origin") => true,
            Some("same-site") => self.same_site,
            _ => false,
        }
    }

    /// The token that the request sent: the field `_token`, `X-CSRF-TOKEN`, or the
    /// encrypted value of the cookie in `X-XSRF-TOKEN`.
    fn sent(ctx: &Context) -> Option<String> {
        // The body as it came: a `RouteSchema` keeps only the fields of its type.
        if let Some(Value::String(token)) = ctx.request.parts.raw(Part::Body).get("_token") {
            return Some(token.clone());
        }

        if let Some(token) = ctx.request.header("x-csrf-token") {
            return Some(token.to_string());
        }

        ctx.request
            .header("x-xsrf-token")
            .and_then(|value| crate::cookie::decode(COOKIE, value))
    }
}

impl Middleware for PreventRequestForgery {
    async fn handle(&self, ctx: Context) -> Result<()> {
        let token = ctx.session.token().map_err(|_| {
            Exception::new(
                "The middleware `csrf` needs the middleware `session` before it, as \
                 `.middleware(\"session\").middleware(\"csrf\")`.",
            )
            .code("E_NO_SESSION")
        })?;

        if !self.passes(&ctx)
            && !Self::sent(&ctx)
                .is_some_and(|sent| athenna_crypt::Crypt::equals(sent.as_bytes(), token.as_bytes()))
        {
            ctx.response.header("X-CSRF-Error", "token-mismatch");

            return Err(ForbiddenException::new("CSRF token mismatch.").code("E_TOKEN_MISMATCH"));
        }

        ctx.next().await;

        // The token may have changed, as at a login, so the cookie has the last one.
        if let Ok(token) = ctx.session.token() {
            let lifetime = Config::get::<HttpConfig>().session.lifetime;

            ctx.response.cookie(
                Cookie::new(COOKIE, token)
                    .http_only(false)
                    .max_age(std::time::Duration::from_secs(lifetime.saturating_mul(60))),
            );
        }

        Ok(())
    }
}
