//! Send a request, follow its redirects and try it again.

use std::path::{Path as StdPath, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use futures_util::TryStreamExt as _;
use http::Method;
use indexmap::IndexMap;
use tokio::io::AsyncWriteExt as _;

use super::{
    Body, ClientOptions, ClientRequest, ClientResponse, ClientStream, HttpClientBuilder,
    RetryObject, Timings,
};
use crate::error::CommonError;
use crate::file::File;

/// The statuses that redirect, when they have a `location`.
const REDIRECTS: [u16; 7] = [300, 301, 302, 303, 304, 307, 308];
/// The statuses that are tried again.
const RETRY_STATUSES: [u16; 10] = [408, 413, 429, 500, 502, 503, 504, 521, 522, 524];
/// The failures of the network that are tried again, by their names.
const RETRY_CODES: [&str; 8] = [
    "ETIMEDOUT",
    "ECONNRESET",
    "EADDRINUSE",
    "ECONNREFUSED",
    "EPIPE",
    "ENOTFOUND",
    "ENETUNREACH",
    "EAI_AGAIN",
];
const USER_AGENT: &str = concat!("athenna/", env!("CARGO_PKG_VERSION"));
/// The most pools of connections to keep, one for each set of options. The oldest one
/// leaves for a new one.
const MOST_CLIENTS: usize = 16;
/// The most time without receiving data, when the builder has no timeout.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

static CLIENTS: LazyLock<Mutex<Vec<(ClientOptions, reqwest::Client)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Send the request, and read its whole body.
pub(super) async fn read(builder: HttpClientBuilder) -> Result<ClientResponse, CommonError> {
    let client = client(&options(&builder))?;
    let mut first = first_request(&builder)?;
    let mut retry_count = 0;

    // The answers are read as JSON, so `accept` asks for JSON. A stream is
    // usually a file, so it keeps the `accept` of reqwest.
    first
        .headers
        .entry("accept".to_string())
        .or_insert_with(|| "application/json".to_string());

    loop {
        let result = match attempt(&client, &builder, &first).await {
            Ok(arrived) => arrived.read(&builder, retry_count).await,
            Err(error) => Err(error),
        };
        let error = match result {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        let delay = retry_delay(&builder, &error, retry_count + 1);

        if delay.is_zero() {
            return finish(&builder, error);
        }

        tokio::time::sleep(delay).await;
        retry_count += 1;

        for hook in &builder.hooks.before_retry {
            hook(&error, retry_count);
        }
    }
}

/// Send the request, and receive its body as it arrives. It is not tried again.
pub(super) async fn stream(builder: HttpClientBuilder) -> Result<ClientStream, CommonError> {
    let client = client(&options(&builder))?;
    let first = first_request(&builder)?;
    let arrived = match attempt(&client, &builder, &first).await {
        Ok(arrived) => arrived,
        Err(error) => return Err(failed(&builder, error)),
    };

    if !arrived.ok && builder.throw_http_errors {
        let response = arrived.view(Vec::new(), 0);

        return Err(failed(&builder, status_error(&arrived.request, response)));
    }

    let body = arrived.response.bytes_stream().map_err(|error| {
        let kind = match error.is_timeout() {
            true => std::io::ErrorKind::TimedOut,
            false => std::io::ErrorKind::Other,
        };

        // Without the URL, which may have a token in its query.
        std::io::Error::new(kind, error.without_url())
    });

    Ok(ClientStream {
        status_code: arrived.status_code,
        ok: arrived.ok,
        headers: arrived.headers,
        url: arrived.request.url,
        request_url: arrived.request_url,
        redirect_urls: arrived.redirect_urls,
        body: Box::pin(tokio_util::io::StreamReader::new(body)),
        piece: bytes::BytesMut::new(),
    })
}

/// Download to a file next to the path, and only then put it in the path.
pub(super) async fn download(
    builder: HttpClientBuilder,
    path: &StdPath,
) -> Result<File, CommonError> {
    let destination = crate::file::absolute(path);
    let mut temporary = destination.clone().into_os_string();

    temporary.push(format!(".{}.tmp", crate::Str::uuid()));

    let temporary = Temporary(Some(PathBuf::from(temporary)));
    let Some(partial) = temporary.0.clone() else {
        return Err(CommonError::io(
            &destination,
            &std::io::Error::other("no path"),
        ));
    };

    crate::file::create_parent(&destination).await?;

    let method = builder.method.clone();
    let mut stream = builder.throw_http_errors(true).stream().await?;
    let url = stream.url.clone();
    let mut file = tokio::fs::File::create(&partial)
        .await
        .map_err(|error| CommonError::io(&partial, &error))?;

    if let Err(error) = tokio::io::copy(&mut stream, &mut file).await {
        let request = ClientRequest {
            method,
            url,
            headers: IndexMap::new(),
            body: None,
        };

        return Err(
            match error
                .into_inner()
                .map(|inner| inner.downcast::<reqwest::Error>())
            {
                Some(Ok(error)) => request_error(&request, *error),
                Some(Err(inner)) => CommonError::io(&partial, &std::io::Error::other(inner)),
                None => CommonError::io(&partial, &std::io::Error::other("the copy failed")),
            },
        );
    }

    file.flush()
        .await
        .map_err(|error| CommonError::io(&partial, &error))?;
    drop(file);
    tokio::fs::rename(&partial, &destination)
        .await
        .map_err(|error| CommonError::io(&destination, &error))?;
    temporary.keep();

    File::new(&destination).load().without_content().await
}

/// Removes the partial download when it is dropped, even when the download stops in the
/// middle, as by a timeout.
struct Temporary(Option<PathBuf>);

impl Temporary {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// An answer whose status and headers arrived, after the redirects.
struct Arrived {
    response: reqwest::Response,
    request: ClientRequest,
    request_url: String,
    redirect_urls: Vec<String>,
    status_code: u16,
    ok: bool,
    headers: IndexMap<String, String>,
    started: Instant,
    first_byte: Duration,
}

impl Arrived {
    /// Read the body, run the hooks of `after_response`, and refuse an error status.
    async fn read(
        self,
        builder: &HttpClientBuilder,
        retry_count: u32,
    ) -> Result<ClientResponse, CommonError> {
        let body = match self.response.bytes().await {
            Ok(body) => body.to_vec(),
            Err(error) => return Err(request_error(&self.request, error)),
        };
        let response = ClientResponse {
            status_code: self.status_code,
            ok: self.ok,
            headers: self.headers,
            url: self.request.url.clone(),
            request_url: self.request_url,
            redirect_urls: self.redirect_urls,
            retry_count,
            timings: timings(self.started, self.first_byte),
            body,
        };

        for hook in &builder.hooks.after_response {
            hook(&response);
        }

        match response.ok {
            true => Ok(response),
            false => Err(status_error(&self.request, response)),
        }
    }

    /// The answer without its body, for the hooks and the errors of a stream.
    fn view(&self, body: Vec<u8>, retry_count: u32) -> ClientResponse {
        ClientResponse {
            status_code: self.status_code,
            ok: self.ok,
            headers: self.headers.clone(),
            url: self.request.url.clone(),
            request_url: self.request_url.clone(),
            redirect_urls: self.redirect_urls.clone(),
            retry_count,
            timings: timings(self.started, self.first_byte),
            body,
        }
    }
}

/// Send the request once, and follow its redirects.
async fn attempt(
    client: &reqwest::Client,
    builder: &HttpClientBuilder,
    first: &ClientRequest,
) -> Result<Arrived, CommonError> {
    let started = Instant::now();
    let request_url = first.url.clone();
    let mut request = first.clone();
    let mut redirect_urls = Vec::new();
    let mut same_site = true;

    loop {
        for hook in &builder.hooks.before_request {
            hook(&mut request);
        }

        let outgoing = outgoing(client, builder, &request, same_site)?;
        let response = match faked(&request) {
            Some(response) => response?,
            None => client
                .execute(outgoing)
                .await
                .map_err(|error| request_error(&request, error))?,
        };
        let first_byte = started.elapsed();
        let status_code = response.status().as_u16();
        let headers = headers(response.headers());
        let location = match builder.follow_redirect && REDIRECTS.contains(&status_code) {
            true => headers.get("location").cloned(),
            false => None,
        };

        let Some(location) = location else {
            return Ok(Arrived {
                response,
                ok: is_ok(status_code, builder.follow_redirect),
                request,
                request_url,
                redirect_urls,
                status_code,
                headers,
                started,
                first_byte,
            });
        };

        if redirect_urls.len() >= builder.max_redirects {
            return Err(network_error(
                &request,
                "ERR_TOO_MANY_REDIRECTS",
                format!(
                    "it was redirected more than {} times",
                    builder.max_redirects
                ),
            ));
        }

        drop(response);

        let current = url::Url::parse(&request.url).map_err(|_| invalid_url(&request))?;
        let next = current.join(&location).map_err(|_| {
            network_error(
                &request,
                "ERR_INVALID_URL",
                "the server redirected to a URL that is not valid".to_string(),
            )
        })?;
        let answer = ClientResponse {
            status_code,
            ok: is_ok(status_code, builder.follow_redirect),
            headers,
            url: request.url.clone(),
            request_url: request_url.clone(),
            redirect_urls: redirect_urls.clone(),
            retry_count: 0,
            timings: timings(started, first_byte),
            body: Vec::new(),
        };
        let server_asked_get =
            status_code == 303 && !matches!(request.method, Method::GET | Method::HEAD);
        let user_asked_get = builder.method_rewriting && !matches!(status_code, 307 | 308);

        if server_asked_get || user_asked_get {
            request.method = Method::GET;
            request.body = None;
            request.headers.shift_remove("content-length");
        }

        if !keeps_secrets(&current, &next) {
            for name in ["host", "cookie", "authorization"] {
                request.headers.shift_remove(name);
            }

            same_site = false;
        }

        request.url = next.to_string();
        redirect_urls.push(request.url.clone());

        for hook in &builder.hooks.before_redirect {
            hook(&mut request, &answer);
        }
    }
}

/// The fake answer of a test, when the fake of [`HttpClient`](super::HttpClient) is on and
/// a pattern matches the URL.
#[cfg(feature = "testing")]
fn faked(request: &ClientRequest) -> Option<Result<reqwest::Response, CommonError>> {
    Some(match super::fake::answer(request)? {
        super::fake::Faked::Failed => Err(network_error(
            request,
            "ECONNREFUSED",
            "the connection was refused by the fake of the test".to_string(),
        )),
        super::fake::Faked::Response(fake) => {
            let mut response = http::Response::new(fake.body);

            *response.status_mut() = http::StatusCode::from_u16(fake.status)
                .unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR);

            for (name, value) in &fake.headers {
                if let (Ok(name), Ok(value)) = (
                    http::header::HeaderName::from_bytes(name.as_bytes()),
                    http::header::HeaderValue::from_str(value),
                ) {
                    response.headers_mut().insert(name, value);
                }
            }

            Ok(reqwest::Response::from(response))
        }
    })
}

/// A normal build has no fake.
#[cfg(not(feature = "testing"))]
fn faked(_: &ClientRequest) -> Option<Result<reqwest::Response, CommonError>> {
    None
}

/// The request of reqwest, with the body, the timeout and the basic authentication.
fn outgoing(
    client: &reqwest::Client,
    builder: &HttpClientBuilder,
    request: &ClientRequest,
    same_site: bool,
) -> Result<reqwest::Request, CommonError> {
    let url = reqwest::Url::parse(&request.url).map_err(|_| invalid_url(request))?;
    let mut outgoing = client.request(request.method.clone(), url);
    let has = |name: &str| request.headers.contains_key(name);

    for (name, value) in &request.headers {
        outgoing = outgoing.header(name.as_str(), value.as_str());
    }

    if same_site
        && !has("authorization")
        && (builder.username.is_some() || builder.password.is_some())
    {
        let username = builder.username.as_deref().unwrap_or_default();
        let password = builder
            .password
            .as_ref()
            .map(|password| password.expose().as_str());
        let credentials = format!("{username}:{}", password.unwrap_or_default());
        let encoded = base64::engine::general_purpose::STANDARD.encode(credentials);

        outgoing = outgoing.header("authorization", format!("Basic {encoded}"));
    }

    if let Some(timeout) = builder.timeout {
        outgoing = outgoing.timeout(timeout);
    }

    outgoing = match &request.body {
        None => outgoing,
        Some(Body::Json(value)) => {
            let json = serde_json::to_vec(value).map_err(|error| CommonError::InvalidData {
                format: "JSON",
                reason: error.to_string(),
            })?;
            let outgoing = match has("content-type") {
                true => outgoing,
                false => outgoing.header("content-type", "application/json"),
            };

            outgoing.body(json)
        }
        Some(Body::Text(text)) => outgoing.body(text.clone()),
        Some(Body::Bytes(bytes)) => outgoing.body(bytes.clone()),
        Some(Body::Form(form)) => outgoing.multipart(form.to_multipart()),
    };

    outgoing.build().map_err(|error| {
        network_error(
            request,
            "ERR_INVALID_HEADER",
            format!("the request is not valid: {}", chain(&error.without_url())),
        )
    })
}

/// The request before the hooks: the URL joined to the prefix, with the query.
fn first_request(builder: &HttpClientBuilder) -> Result<ClientRequest, CommonError> {
    let path = builder.url.clone().unwrap_or_default();
    let url = match builder.prefix_url.as_deref() {
        Some(prefix) if !prefix.is_empty() => match prefix.ends_with('/') {
            true => format!("{prefix}{path}"),
            false => format!("{prefix}/{path}"),
        },
        _ => path,
    };
    let mut parsed = url::Url::parse(&url).map_err(|error| CommonError::InvalidData {
        format: "URL",
        reason: error.to_string(),
    })?;

    // The query of the builder replaces the one of the URL.
    if !builder.query.is_empty() {
        parsed
            .query_pairs_mut()
            .clear()
            .extend_pairs(&builder.query);
    }

    let mut headers = builder.headers.clone();

    if !headers.contains_key("user-agent") {
        headers.insert("user-agent".to_string(), USER_AGENT.to_string());
    }

    Ok(ClientRequest {
        method: builder.method.clone(),
        url: parsed.to_string(),
        headers,
        body: builder.body.clone(),
    })
}

/// Whether a redirect may keep the cookies and the passwords. Another site does not
/// receive them, and neither does an address without TLS.
fn keeps_secrets(current: &url::Url, next: &url::Url) -> bool {
    let downgrade = current.scheme() == "https" && next.scheme() != "https";

    !downgrade && next.host_str() == current.host_str() && next.port() == current.port()
}

/// The options of the pool. Without a timeout of its own, a request stops after 30
/// seconds without data. With one, only the whole time counts.
fn options(builder: &HttpClientBuilder) -> ClientOptions {
    let mut options = builder.client.clone();

    options.read_timeout = options.read_timeout.or(match builder.timeout {
        Some(_) => None,
        None => Some(READ_TIMEOUT),
    });

    options
}

/// The client of reqwest for the options, with its pool of connections.
fn client(options: &ClientOptions) -> Result<reqwest::Client, CommonError> {
    let mut clients = CLIENTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    if let Some((_, client)) = clients.iter().find(|(known, _)| known == options) {
        return Ok(client.clone());
    }

    let client = new_client(options)?;

    if clients.len() >= MOST_CLIENTS {
        clients.remove(0);
    }

    clients.push((options.clone(), client.clone()));

    Ok(client)
}

fn new_client(options: &ClientOptions) -> Result<reqwest::Client, CommonError> {
    let invalid = |format: &'static str| {
        move |error: reqwest::Error| CommonError::InvalidData {
            format,
            reason: chain(&error),
        }
    };
    // The redirects are followed here, not by reqwest, and the proxies of the
    // environment are ignored.
    let mut client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(options.connect_timeout);

    if let Some(timeout) = options.read_timeout {
        client = client.read_timeout(timeout);
    }

    if !options.decompress {
        client = client.no_gzip().no_brotli().no_deflate();
    }

    if !options.http2 {
        client = client.http1_only();
    }

    if let Some(address) = options.local_address {
        client = client.local_address(address);
    }

    if let Some(jar) = &options.cookie_jar {
        client = client.cookie_provider(jar.0.clone());
    }

    if let Some(https) = &options.https {
        client = client.tls_danger_accept_invalid_certs(!https.reject_unauthorized);

        if let Some(authority) = &https.certificate_authority {
            let certificates =
                reqwest::Certificate::from_pem_bundle(authority).map_err(invalid("PEM"))?;

            client = client.tls_certs_only(certificates);
        }

        match (&https.certificate, &https.key) {
            (Some(certificate), Some(key)) => {
                let mut pem = certificate.clone();

                pem.push(b'\n');
                pem.extend_from_slice(key.expose());
                client =
                    client.identity(reqwest::Identity::from_pem(&pem).map_err(invalid("PEM"))?);
            }
            (None, None) => {}
            _ => {
                return Err(CommonError::InvalidData {
                    format: "PEM",
                    reason: "the certificate and its key must be given together".to_string(),
                });
            }
        }
    }

    client.build().map_err(|error| {
        let mut reason = chain(&error);

        // A Docker image without the certificates of the system.
        if reason.contains("No CA certificates") {
            reason.push_str(": install the package `ca-certificates`");
        }

        CommonError::InvalidData {
            format: "TLS",
            reason,
        }
    })
}

/// The time until the next try. Zero does not try again.
fn retry_delay(builder: &HttpClientBuilder, error: &CommonError, attempt: u32) -> Duration {
    let retry_after = match error {
        CommonError::HttpStatus { response, .. } => {
            response.header("retry-after").and_then(retry_after)
        }
        _ => None,
    };
    let computed_delay = computed_delay(builder, error, attempt, retry_after);

    match &builder.retry_strategy {
        Some(strategy) => strategy(
            error,
            attempt,
            &RetryObject {
                computed_delay,
                retry_after,
            },
        ),
        None => computed_delay,
    }
}

fn computed_delay(
    builder: &HttpClientBuilder,
    error: &CommonError,
    attempt: u32,
    retry_after: Option<Duration>,
) -> Duration {
    let (method, retries) = match error {
        CommonError::HttpRequest { method, code, .. } => {
            (method, RETRY_CODES.contains(&code.as_str()))
        }
        CommonError::HttpStatus { method, status, .. } => (method, RETRY_STATUSES.contains(status)),
        _ => return Duration::ZERO,
    };
    let retried_method =
        ["GET", "PUT", "HEAD", "DELETE", "OPTIONS", "TRACE"].contains(&method.as_str());

    if attempt > builder.retry_limit || !retried_method || !retries {
        return Duration::ZERO;
    }

    if let CommonError::HttpStatus { status, .. } = error {
        if let Some(retry_after) = retry_after {
            return match builder.timeout {
                Some(timeout) if retry_after > timeout => Duration::ZERO,
                _ => retry_after,
            };
        }

        if *status == 413 {
            return Duration::ZERO;
        }
    }

    let backoff = Duration::from_secs(1).saturating_mul(1 << attempt.saturating_sub(1).min(20));

    backoff + Duration::from_millis(crate::random::below(100))
}

/// The time in `retry-after`: seconds, or a date.
fn retry_after(value: &str) -> Option<Duration> {
    let value = value.trim();

    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte))
    {
        let seconds: f64 = value.parse().ok()?;

        return match seconds > 0.0 {
            true => Duration::try_from_secs_f64(seconds).ok(),
            false => None,
        };
    }

    let date = http_date(value)?;

    Some(
        date.duration_since(SystemTime::now())
            .unwrap_or(Duration::from_millis(1)),
    )
}

/// Read a date of HTTP, such as `Sun, 06 Nov 1994 08:49:37 GMT`.
fn http_date(value: &str) -> Option<SystemTime> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts.as_slice() else {
        return None;
    };
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|name| name == month)?;
    let day: u64 = day.parse().ok()?;
    let year: i64 = year.parse().ok()?;
    let clock: Vec<u64> = time
        .split(':')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [hours, minutes, seconds] = clock.as_slice() else {
        return None;
    };
    let days = days_from_civil(year, u64::try_from(month).ok()? + 1, day)?;
    let seconds = days.checked_mul(86_400)? + hours * 3_600 + minutes * 60 + seconds;

    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// The days since 1970-01-01, by the algorithm of Howard Hinnant.
fn days_from_civil(year: i64, month: u64, day: u64) -> Option<u64> {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = u64::try_from(year - era * 400).ok()?;
    let month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month + 2) / 5 + day.checked_sub(1)?;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + i64::try_from(day_of_era).ok()? - 719_468;

    u64::try_from(days).ok()
}

/// Return an error status as an answer, when the builder asks, or run the hooks of
/// `before_error`.
fn finish(builder: &HttpClientBuilder, error: CommonError) -> Result<ClientResponse, CommonError> {
    match error {
        CommonError::HttpStatus { response, .. } if !builder.throw_http_errors => Ok(*response),
        error => Err(failed(builder, error)),
    }
}

fn failed(builder: &HttpClientBuilder, error: CommonError) -> CommonError {
    builder
        .hooks
        .before_error
        .iter()
        .fold(error, |error, hook| hook(error))
}

fn is_ok(status: u16, follow_redirect: bool) -> bool {
    let last = if follow_redirect { 299 } else { 399 };

    (200..=last).contains(&status) || status == 304
}

fn timings(started: Instant, first_byte: Duration) -> Timings {
    let total = started.elapsed();

    Timings {
        first_byte,
        download: total.saturating_sub(first_byte),
        total,
    }
}

fn headers(map: &http::HeaderMap) -> IndexMap<String, String> {
    let mut headers: IndexMap<String, String> = IndexMap::new();

    for (name, value) in map {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();

        headers
            .entry(name.as_str().to_string())
            .and_modify(|joined| {
                joined.push_str(", ");
                joined.push_str(&value);
            })
            .or_insert(value);
    }

    headers
}

fn status_error(request: &ClientRequest, response: ClientResponse) -> CommonError {
    CommonError::HttpStatus {
        method: request.method.to_string(),
        url: safe_url(&request.url),
        status: response.status_code,
        response: Box::new(response),
    }
}

fn invalid_url(request: &ClientRequest) -> CommonError {
    network_error(
        request,
        "ERR_INVALID_URL",
        "the URL is not valid".to_string(),
    )
}

fn network_error(request: &ClientRequest, code: &str, reason: String) -> CommonError {
    CommonError::HttpRequest {
        method: request.method.to_string(),
        url: safe_url(&request.url),
        code: code.to_string(),
        reason,
    }
}

/// The error of reqwest, with the name of the failure, such as `ETIMEDOUT`.
fn request_error(request: &ClientRequest, error: reqwest::Error) -> CommonError {
    let error = error.without_url();
    let code = code(&error);
    let reason = match code {
        "ETIMEDOUT" => "it took too long".to_string(),
        "ECONNREFUSED" => "the server refused the connection".to_string(),
        "ECONNRESET" => "the connection was closed".to_string(),
        "ENOTFOUND" => "the address of the server was not found".to_string(),
        "ENETUNREACH" => "the network of the server cannot be reached".to_string(),
        "EPIPE" => "the connection was closed while sending".to_string(),
        "EADDRINUSE" => "the local address is in use".to_string(),
        _ => chain(&error),
    };

    network_error(request, code, reason)
}

fn code(error: &reqwest::Error) -> &'static str {
    use std::io::ErrorKind;

    if error.is_timeout() {
        return "ETIMEDOUT";
    }

    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);

    while let Some(current) = source {
        if let Some(io) = current.downcast_ref::<std::io::Error>() {
            match io.kind() {
                ErrorKind::ConnectionRefused => return "ECONNREFUSED",
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => return "ECONNRESET",
                ErrorKind::AddrInUse => return "EADDRINUSE",
                ErrorKind::BrokenPipe => return "EPIPE",
                ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable => return "ENETUNREACH",
                ErrorKind::TimedOut => return "ETIMEDOUT",
                _ => {}
            }
        }

        let text = current.to_string();

        if text.contains("dns error") || text.contains("failed to lookup address") {
            return "ENOTFOUND";
        }

        source = current.source();
    }

    match error.is_body() || error.is_decode() {
        true => "ERR_READING_RESPONSE_STREAM",
        false => "ERR_REQUEST",
    }
}

/// The error and its causes, in one line.
fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut source = Some(error);

    while let Some(current) = source {
        let text = current.to_string();

        if !parts.iter().any(|part| part.contains(&text)) {
            parts.push(text);
        }

        source = current.source();
    }

    parts.join(": ")
}

/// The URL without its query, its fragment and its password, which may have secrets.
pub(super) fn safe_url(url: &str) -> String {
    let Ok(mut url) = url::Url::parse(url) else {
        return "the URL".to_string();
    };

    url.set_query(None);
    url.set_fragment(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);

    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_timeout_is_only_the_default_without_a_timeout() {
        let builder = HttpClientBuilder::new();
        let read = |builder: &HttpClientBuilder| options(builder).read_timeout;

        assert_eq!(read(&builder), Some(READ_TIMEOUT));
        assert_eq!(
            read(&builder.clone().timeout(Duration::from_secs(120))),
            None
        );
        assert_eq!(
            read(
                &builder
                    .timeout(Duration::from_secs(120))
                    .read_timeout(Duration::from_secs(5))
            ),
            Some(Duration::from_secs(5))
        );
    }

    #[test]
    fn a_redirect_keeps_the_secrets_only_in_the_same_site_with_tls() {
        let keeps = |from: &str, to: &str| {
            keeps_secrets(
                &url::Url::parse(from).unwrap(),
                &url::Url::parse(to).unwrap(),
            )
        };

        assert!(keeps("https://example.com/a", "https://example.com/b"));
        assert!(keeps("http://example.com/a", "http://example.com/b"));
        assert!(keeps("http://example.com/a", "https://example.com/b"));
        assert!(!keeps("https://example.com/a", "http://example.com/b"));
        assert!(!keeps("https://example.com/a", "https://api.example.com/b"));
        assert!(!keeps(
            "https://example.com/a",
            "https://example.com:8443/b"
        ));
    }

    #[test]
    fn reads_the_dates_of_http() {
        let date = http_date("Sun, 06 Nov 1994 08:49:37 GMT").unwrap();

        assert_eq!(
            date.duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            784_111_777
        );
        assert_eq!(http_date("Sunday, 06-Nov-94 08:49:37 GMT"), None);
        assert_eq!(retry_after("0.05"), Some(Duration::from_millis(50)));
        assert_eq!(retry_after("0"), None);
        assert_eq!(
            retry_after("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(Duration::from_millis(1))
        );
    }
}
