//! The tests of `HttpClient`, against a server on 127.0.0.1.
#![cfg(feature = "http-client")]

mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_common::{
    Body, ClientResponse, CommonError, CookieJar, FormData, HttpClient, HttpClientBuilder, Method,
};
use support::server::{Server, echo};

/// Try again soon, so the tests do not wait the seconds of Node.js.
fn fast(builder: HttpClientBuilder) -> HttpClientBuilder {
    builder.retry_strategy(|_, _, retry| match retry.computed_delay.is_zero() {
        true => Duration::ZERO,
        false => Duration::from_millis(10),
    })
}

#[tokio::test]
async fn sends_each_method() {
    let server = Server::start().await;
    let url = format!("{}/echo", server.url);
    let builder = HttpClientBuilder::new().body(json!({ "name": "Ana" }));

    let get = HttpClient::get(&url).await.unwrap();
    let post = builder.clone().post(&url).await.unwrap();
    let put = builder.clone().put(&url).await.unwrap();
    let patch = builder.clone().patch(&url).await.unwrap();
    let delete = HttpClient::delete(&url).await.unwrap();
    let head = HttpClient::head(&url).await.unwrap();

    assert_eq!(echo(get.bytes())["method"], "GET");
    assert_eq!(echo(post.bytes())["method"], "POST");
    assert_eq!(echo(post.bytes())["body"], r#"{"name":"Ana"}"#);
    assert_eq!(
        echo(post.bytes())["headers"]["content-type"],
        "application/json"
    );
    assert_eq!(echo(put.bytes())["method"], "PUT");
    assert_eq!(echo(patch.bytes())["method"], "PATCH");
    assert_eq!(echo(delete.bytes())["method"], "DELETE");
    assert!(head.ok);
    assert!(head.bytes().is_empty());

    for static_call in [
        HttpClient::post(&url).await.unwrap(),
        HttpClient::put(&url).await.unwrap(),
        HttpClient::patch(&url).await.unwrap(),
    ] {
        assert_eq!(static_call.status_code, 200);
    }
}

#[tokio::test]
async fn the_options_of_a_method_come_after_it() {
    let server = Server::start().await;
    let url = format!("{}/echo", server.url);

    let post = HttpClient::post(&url)
        .header("x-app", "athenna")
        .body(json!({ "name": "Ana" }))
        .await
        .unwrap();
    let get = HttpClient::get(&url).query("page", 2).await.unwrap();
    let delete = HttpClient::delete(&url)
        .header("x-app", "athenna")
        .await
        .unwrap();

    assert_eq!(echo(post.bytes())["method"], "POST");
    assert_eq!(echo(post.bytes())["body"], r#"{"name":"Ana"}"#);
    assert_eq!(echo(post.bytes())["headers"]["x-app"], "athenna");
    assert_eq!(echo(get.bytes())["path"], "/echo?page=2");
    assert_eq!(echo(delete.bytes())["method"], "DELETE");
    assert_eq!(echo(delete.bytes())["headers"]["x-app"], "athenna");
}

#[tokio::test]
async fn reads_the_body_as_json_text_or_bytes() {
    let server = Server::start().await;
    let response = HttpClient::get(format!("{}/echo?page=1", server.url))
        .await
        .unwrap();
    let body: Value = response.json().unwrap();

    assert!(response.ok);
    assert_eq!(response.status_code, 200);
    assert_eq!(body["path"], "/echo?page=1");
    assert_eq!(response.text(), body.to_string());
    assert_eq!(
        response.header("Content-Length"),
        Some(body.to_string().len().to_string().as_str())
    );
    assert!(matches!(
        HttpClient::get(format!("{}/file", server.url))
            .await
            .unwrap()
            .json::<Value>(),
        Err(CommonError::InvalidData { format: "JSON", .. })
    ));
}

#[tokio::test]
async fn the_builder_of_set_builder_is_the_start_of_the_others() {
    let server = Server::start().await;

    HttpClient::set_builder(
        HttpClientBuilder::new()
            .prefix_url(&server.url)
            .header("x-app", "athenna"),
    );

    // A static request first: its method and URL must not stay in the shared builder.
    let static_call = HttpClient::post("/echo?from=static").await.unwrap();
    let from_default = HttpClient::builder().request().await;
    let after = HttpClient::builder().get("/echo").await.unwrap();
    let fresh = HttpClientBuilder::new()
        .get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(echo(static_call.bytes())["method"], "POST");
    assert_eq!(echo(static_call.bytes())["headers"]["x-app"], "athenna");
    // Without a URL, it goes to the prefix alone, which the server does not know.
    assert!(matches!(
        from_default,
        Err(CommonError::HttpStatus { status: 404, .. })
    ));
    assert_eq!(echo(after.bytes())["method"], "GET");
    assert_eq!(echo(after.bytes())["path"], "/echo");
    assert_eq!(echo(after.bytes())["headers"]["x-app"], "athenna");
    assert_eq!(echo(fresh.bytes())["headers"].get("x-app"), None);
}

#[tokio::test]
async fn joins_the_prefix_and_the_url() {
    let server = Server::start().await;

    for prefix in [server.url.clone(), format!("{}/", server.url)] {
        let response = HttpClientBuilder::new()
            .prefix_url(prefix)
            .get("/echo")
            .await
            .unwrap();

        assert_eq!(response.url, format!("{}/echo", server.url));
    }

    let from_url = HttpClientBuilder::new()
        .prefix_url(&server.url)
        .url("echo")
        .get("")
        .await
        .unwrap();

    assert_eq!(echo(from_url.bytes())["method"], "GET");
}

#[tokio::test]
async fn input_sets_keys_and_body_replaces_them() {
    let server = Server::start().await;
    let url = format!("{}/echo", server.url);
    let sent = Arc::new(Mutex::new(None));
    let seen = sent.clone();

    let response = HttpClientBuilder::new()
        .before_request(move |request| *seen.lock().unwrap() = request.body.clone())
        .input("id", 1)
        .input("name", "Ana")
        .post(&url)
        .await
        .unwrap();

    assert_eq!(echo(response.bytes())["body"], r#"{"id":1,"name":"Ana"}"#);
    assert_eq!(
        *sent.lock().unwrap(),
        Some(Body::Json(json!({ "id": 1, "name": "Ana" })))
    );

    let replaced = HttpClientBuilder::new()
        .input("id", 1)
        .input("name", "Ana")
        .body(json!({ "name": "Ana" }))
        .post(&url)
        .await
        .unwrap();

    assert_eq!(echo(replaced.bytes())["body"], r#"{"name":"Ana"}"#);
}

#[tokio::test]
async fn sends_texts_bytes_and_forms() {
    let server = Server::start().await;
    let url = format!("{}/echo", server.url);

    let text = HttpClientBuilder::new()
        .body("hello")
        .post(&url)
        .await
        .unwrap();
    let bytes = HttpClientBuilder::new()
        .body(b"bytes".to_vec())
        .post(&url)
        .await
        .unwrap();
    let form =
        FormData::new()
            .append("name", "Ana")
            .append_file("avatar", b"PNG".to_vec(), "avatar.png");
    let form = HttpClientBuilder::new()
        .body(form)
        .post(&url)
        .await
        .unwrap();
    let form = echo(form.bytes());

    assert_eq!(echo(text.bytes())["body"], "hello");
    assert_eq!(echo(text.bytes())["headers"].get("content-type"), None);
    assert_eq!(echo(bytes.bytes())["body"], "bytes");
    assert!(
        form["headers"]["content-type"]
            .as_str()
            .unwrap()
            .starts_with("multipart/form-data; boundary=")
    );
    assert!(
        form["body"]
            .as_str()
            .unwrap()
            .contains(r#"name="avatar"; filename="avatar.png""#)
    );
    assert!(
        form["body"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("content-type: image/png")
    );
    assert!(form["body"].as_str().unwrap().contains("Ana"));
}

#[tokio::test]
async fn the_query_of_the_builder_replaces_the_one_of_the_url() {
    let server = Server::start().await;
    let path =
        |response: ClientResponse| echo(response.bytes())["path"].as_str().unwrap().to_string();
    let url = format!("{}/echo?old=1", server.url);

    let set = HttpClientBuilder::new()
        .query("page", 1)
        .query("name", "Ana Lima")
        .get(&url)
        .await
        .unwrap();
    let replaced = HttpClientBuilder::new()
        .query("page", 2)
        .search_params([("page", "1"), ("limit", "10")])
        .safe_query("page", 9)
        .remove_query("limit")
        .get(&url)
        .await
        .unwrap();
    let kept = HttpClientBuilder::new().get(&url).await.unwrap();
    let safe = HttpClientBuilder::new()
        .safe_query("page", 1)
        .safe_query("page", 2)
        .safe_query("limit", 10)
        .get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(path(set), "/echo?page=1&name=Ana+Lima");
    assert_eq!(path(replaced), "/echo?page=1");
    assert_eq!(path(kept), "/echo?old=1");
    assert_eq!(path(safe), "/echo?page=1&limit=10");
}

#[tokio::test]
async fn sets_and_removes_headers() {
    let server = Server::start().await;
    let response = HttpClientBuilder::new()
        .header("X-One", 1)
        .safe_header("x-one", 2)
        .header("x-two", "2")
        .remove_header("X-Two")
        .when(true, |builder| builder.header("x-when", "yes"))
        .when(false, |builder| builder.header("x-never", "yes"))
        .when_some(Some("acme"), |builder, tenant| {
            builder.header("x-tenant", tenant)
        })
        .when_some(None::<&str>, |builder, tenant| {
            builder.header("x-none", tenant)
        })
        .get(format!("{}/echo", server.url))
        .await
        .unwrap();
    let headers = &echo(response.bytes())["headers"];

    assert_eq!(headers["x-one"], "1");
    assert_eq!(headers["x-when"], "yes");
    assert_eq!(headers["x-tenant"], "acme");
    assert!(
        headers["user-agent"]
            .as_str()
            .unwrap()
            .starts_with("athenna/")
    );

    for missing in ["x-two", "x-never", "x-none"] {
        assert_eq!(headers.get(missing), None);
    }

    let replaced = HttpClientBuilder::new()
        .header("x-old", 1)
        .headers([("x-new", "1")])
        .get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(echo(replaced.bytes())["headers"].get("x-old"), None);
}

#[tokio::test]
async fn asks_for_json_unless_another_accept_is_set() {
    let server = Server::start().await;
    let url = format!("{}/echo", server.url);
    let accept = |bytes: &[u8]| echo(bytes)["headers"]["accept"].clone();

    let default = HttpClient::get(&url).await.unwrap();
    let html = HttpClientBuilder::new()
        .header("Accept", "text/html")
        .get(&url)
        .await
        .unwrap();
    let mut stream = HttpClientBuilder::new().url(&url).stream().await.unwrap();
    let mut streamed = Vec::new();

    stream.read_to_end(&mut streamed).await.unwrap();

    assert_eq!(accept(default.bytes()), "application/json");
    assert_eq!(accept(html.bytes()), "text/html");
    assert_ne!(accept(&streamed), "application/json");
}

#[tokio::test]
async fn a_stream_of_the_answer_gives_its_pieces() {
    use athenna_common::stream::StreamExt;

    let server = Server::start().await;
    let url = format!("{}/echo", server.url);
    let stream = HttpClientBuilder::new().url(&url).stream().await.unwrap();
    let pieces: Vec<_> = stream.map(Result::unwrap).collect().await;

    assert!(!pieces.is_empty());
    assert_eq!(echo(&pieces.concat())["method"], "GET");
}

#[tokio::test]
async fn an_error_status_is_an_error_with_the_answer() {
    let server = Server::start().await;
    let error = HttpClient::get(format!("{}/status/404?token=secret", server.url))
        .await
        .unwrap_err();

    let CommonError::HttpStatus {
        status, response, ..
    } = &error
    else {
        panic!("{error:?}");
    };

    assert!(!format!("{error:?}").contains("secret"));
    assert_eq!(*status, 404);
    assert_eq!(echo(response.bytes())["path"], "/status/404?token=secret");
    assert_eq!(
        error.to_string(),
        format!(
            "`GET {}/status/404` answered with the status 404",
            server.url
        )
    );
    assert_eq!(Exception::from(error).status, 500);
}

#[tokio::test]
async fn without_throw_http_errors_the_answer_comes_back() {
    let server = Server::start().await;
    let response = HttpClientBuilder::new()
        .throw_http_errors(false)
        .get(format!("{}/status/404", server.url))
        .await
        .unwrap();

    assert!(!response.ok);
    assert_eq!(response.status_code, 404);
}

#[tokio::test]
async fn tries_again_as_node() {
    let server = Server::start().await;
    let retried = Arc::new(Mutex::new(Vec::new()));
    let seen = retried.clone();

    let response = fast(HttpClientBuilder::new())
        .before_retry(move |error, count| seen.lock().unwrap().push((count, error.to_string())))
        .get(format!("{}/flaky", server.url))
        .await
        .unwrap();

    assert_eq!(response.text(), "try 3");
    assert_eq!(response.retry_count, 2);
    assert_eq!(retried.lock().unwrap().len(), 2);
    assert_eq!(retried.lock().unwrap()[0].0, 1);

    // Without throwing, an error status is still tried again, as in `got`.
    let answer = fast(HttpClientBuilder::new())
        .throw_http_errors(false)
        .get(format!("{}/status/503", server.url))
        .await
        .unwrap();

    assert_eq!(answer.status_code, 503);
    assert_eq!(server.hits("/status/503"), 3);
}

#[tokio::test]
async fn only_some_methods_and_statuses_are_tried_again() {
    let server = Server::start().await;
    let cases = [
        (HttpClientBuilder::new().method(Method::POST), "/status/500"),
        (HttpClientBuilder::new(), "/status/404"),
        (HttpClientBuilder::new(), "/status/413"),
        (HttpClientBuilder::new().retry(0), "/status/502"),
        (HttpClientBuilder::new().retry(5), "/status/504"),
    ];

    for (builder, path) in cases {
        fast(builder)
            .throw_http_errors(false)
            .url(format!("{}{path}", server.url))
            .request()
            .await
            .unwrap();
    }

    assert_eq!(server.hits("/status/500"), 1);
    assert_eq!(server.hits("/status/404"), 1);
    assert_eq!(server.hits("/status/413"), 1);
    assert_eq!(server.hits("/status/502"), 1);
    assert_eq!(server.hits("/status/504"), 6);
}

#[tokio::test]
async fn the_strategy_receives_the_time_of_retry_after() {
    let server = Server::start().await;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();

    let error = HttpClientBuilder::new()
        .retry_strategy(move |_, count, retry| {
            seen.lock()
                .unwrap()
                .push((count, retry.retry_after, retry.computed_delay));
            Duration::ZERO
        })
        .get(format!("{}/status/429?retry_after=0.05", server.url))
        .await
        .unwrap_err();

    assert!(matches!(error, CommonError::HttpStatus { status: 429, .. }));
    assert_eq!(
        *asked.lock().unwrap(),
        [(
            1,
            Some(Duration::from_millis(50)),
            Duration::from_millis(50)
        )]
    );
}

#[tokio::test]
async fn follows_redirects_as_node() {
    let server = Server::start().await;
    let redirect = |code: u16| format!("{}/redirect/{code}?to=/echo", server.url);
    let post = |url: String| HttpClientBuilder::new().body("data").post(url);

    let see_other = post(redirect(303)).await.unwrap();
    let temporary = post(redirect(307)).await.unwrap();
    let moved = post(redirect(301)).await.unwrap();
    let rewritten = HttpClientBuilder::new()
        .method_rewriting(true)
        .body("data")
        .post(redirect(302))
        .await
        .unwrap();

    assert_eq!(echo(see_other.bytes())["method"], "GET");
    assert_eq!(echo(see_other.bytes())["body"], "");
    assert_eq!(echo(temporary.bytes())["method"], "POST");
    assert_eq!(echo(temporary.bytes())["body"], "data");
    assert_eq!(echo(moved.bytes())["method"], "POST");
    assert_eq!(echo(rewritten.bytes())["method"], "GET");
    assert_eq!(see_other.request_url, redirect(303));
    assert_eq!(see_other.url, format!("{}/echo", server.url));
    assert_eq!(see_other.redirect_urls, [format!("{}/echo", server.url)]);
}

#[tokio::test]
async fn stops_following_redirects_when_asked() {
    let server = Server::start().await;
    let stopped = HttpClientBuilder::new()
        .follow_redirect(false)
        .get(format!("{}/redirect/302?to=/echo", server.url))
        .await
        .unwrap();
    let error = HttpClientBuilder::new()
        .max_redirects(3)
        .get(format!("{}/loop", server.url))
        .await
        .unwrap_err();

    assert!(stopped.ok);
    assert_eq!(stopped.status_code, 302);
    assert_eq!(stopped.header("location"), Some("/echo"));
    assert!(
        matches!(error, CommonError::HttpRequest { ref code, .. } if code == "ERR_TOO_MANY_REDIRECTS")
    );
    assert_eq!(server.hits("/loop"), 4);
}

#[tokio::test]
async fn another_site_does_not_receive_the_secrets() {
    let server = Server::start().await;
    let other = format!("http://localhost:{}/echo", server.port);
    let send = |to: String| {
        HttpClientBuilder::new()
            .header("authorization", "Bearer token")
            .header("cookie", "session=abc")
            .header("x-api-key", "key")
            .get(format!("{}/redirect/302?to={to}", server.url))
    };

    let same = echo(send("/echo".to_string()).await.unwrap().bytes());
    let cross = echo(send(other).await.unwrap().bytes());

    assert_eq!(same["headers"]["authorization"], "Bearer token");
    assert_eq!(same["headers"]["cookie"], "session=abc");
    assert_eq!(cross["headers"].get("authorization"), None);
    assert_eq!(cross["headers"].get("cookie"), None);
    // As in `got`, other headers go on: only send a key to a site that redirects to
    // places you trust.
    assert_eq!(cross["headers"]["x-api-key"], "key");
}

#[tokio::test]
async fn runs_the_hooks() {
    let server = Server::start().await;
    let events = Arc::new(Mutex::new(Vec::new()));
    let (before, redirect, after) = (events.clone(), events.clone(), events.clone());

    let response = HttpClientBuilder::new()
        .before_request(move |request| {
            before
                .lock()
                .unwrap()
                .push(format!("request {}", request.url));
            request
                .headers
                .insert("x-hook".to_string(), "1".to_string());
        })
        .before_redirect(move |request, response| {
            redirect
                .lock()
                .unwrap()
                .push(format!("redirect {} {}", response.status_code, request.url));
        })
        .after_response(move |response| {
            after
                .lock()
                .unwrap()
                .push(format!("response {}", response.status_code))
        })
        .get(format!("{}/redirect/302?to=/echo", server.url))
        .await
        .unwrap();

    assert_eq!(echo(response.bytes())["headers"]["x-hook"], "1");
    assert_eq!(
        *events.lock().unwrap(),
        [
            format!("request {}/redirect/302?to=/echo", server.url),
            format!("redirect 302 {}/echo", server.url),
            format!("request {}/echo", server.url),
            "response 200".to_string(),
        ]
    );
}

#[tokio::test]
async fn before_error_changes_the_error() {
    let server = Server::start().await;
    let error = HttpClientBuilder::new()
        .before_error(|_| CommonError::InvalidNumber("changed".to_string()))
        .get(format!("{}/status/400", server.url))
        .await
        .unwrap_err();

    assert_eq!(error, CommonError::InvalidNumber("changed".to_string()));
}

#[tokio::test]
async fn timeouts_stop_the_request() {
    let server = Server::start().await;
    let code = |error: CommonError| match error {
        CommonError::HttpRequest { code, .. } => code,
        error => panic!("{error:?}"),
    };

    let whole = HttpClientBuilder::new()
        .retry(0)
        .timeout(Duration::from_millis(200))
        .get(format!("{}/slow", server.url))
        .await
        .unwrap_err();
    let stalled = HttpClientBuilder::new()
        .retry(0)
        .read_timeout(Duration::from_millis(200))
        .get(format!("{}/stall", server.url))
        .await
        .unwrap_err();

    assert_eq!(code(whole), "ETIMEDOUT");
    assert_eq!(code(stalled), "ETIMEDOUT");
}

#[tokio::test]
async fn the_read_timeout_also_counts_while_the_server_prepares_the_answer() {
    let server = Server::start().await;
    let slow = format!("{}/slow?ms=600", server.url);
    let builder = HttpClientBuilder::new().retry(0);

    let idle = builder
        .clone()
        .read_timeout(Duration::from_millis(200))
        .get(&slow)
        .await;
    let whole = builder
        .timeout(Duration::from_secs(5))
        .get(&slow)
        .await
        .unwrap();

    assert!(matches!(idle, Err(CommonError::HttpRequest { ref code, .. }) if code == "ETIMEDOUT"));
    assert_eq!(whole.text(), "late");
}

#[tokio::test]
async fn a_closed_port_is_refused_without_secrets_in_the_error() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    drop(listener);

    let error = HttpClientBuilder::new()
        .retry(0)
        .get(format!(
            "http://ana:password@127.0.0.1:{port}/users?token=secret"
        ))
        .await
        .unwrap_err();

    for secret in ["secret", "password", "ana"] {
        assert!(!format!("{error:?}").contains(secret));
    }

    assert_eq!(
        error.to_string(),
        format!(
            "`GET http://127.0.0.1:{port}/users` failed: the server refused the connection (ECONNREFUSED)"
        )
    );
}

#[tokio::test]
async fn sends_the_basic_authentication_after_the_hooks() {
    let server = Server::start().await;
    let seen = Arc::new(Mutex::new(None));
    let hook = seen.clone();

    let response = HttpClientBuilder::new()
        .username("ana")
        .password("secret")
        .before_request(move |request| {
            *hook.lock().unwrap() = request.headers.get("authorization").cloned()
        })
        .get(format!("{}/echo", server.url))
        .await
        .unwrap();

    assert_eq!(
        echo(response.bytes())["headers"]["authorization"],
        "Basic YW5hOnNlY3JldA=="
    );
    assert_eq!(*seen.lock().unwrap(), None);
}

#[tokio::test]
async fn the_jar_keeps_the_cookies() {
    let server = Server::start().await;
    let jar = CookieJar::new();
    let builder = HttpClientBuilder::new().cookie_jar(jar.clone());

    builder
        .clone()
        .get(format!("{}/cookie", server.url))
        .await
        .unwrap();

    let response = builder.get(format!("{}/echo", server.url)).await.unwrap();

    assert_eq!(echo(response.bytes())["headers"]["cookie"], "session=abc");
    assert_eq!(jar.cookies(&server.url).as_deref(), Some("session=abc"));
}

#[tokio::test]
async fn streams_the_body() {
    let server = Server::start().await;
    let mut stream = HttpClientBuilder::new()
        .url(format!("{}/file", server.url))
        .stream()
        .await
        .unwrap();
    let mut content = Vec::new();

    assert_eq!(stream.header("content-type"), Some("application/pdf"));

    stream.read_to_end(&mut content).await.unwrap();

    assert_eq!(content.len(), 1000);
    assert!(matches!(
        HttpClientBuilder::new()
            .url(format!("{}/status/404", server.url))
            .stream()
            .await,
        Err(CommonError::HttpStatus { status: 404, .. })
    ));
}

#[tokio::test]
async fn downloads_to_a_file() {
    let server = Server::start().await;
    let folder = std::env::temp_dir().join(format!("athenna-download-{}", Str::uuid()));
    let path = folder.join("reports/report.pdf");

    let file = HttpClient::download(format!("{}/file", server.url), &path)
        .await
        .unwrap();

    assert_eq!(file.file_size.as_deref(), Some("1000B"));
    assert_eq!(std::fs::read(&path).unwrap().len(), 1000);

    let error = HttpClient::download(
        format!("{}/status/404", server.url),
        folder.join("missing.pdf"),
    )
    .await;
    let files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    assert!(matches!(
        error,
        Err(CommonError::HttpStatus { status: 404, .. })
    ));
    assert_eq!(files, ["reports"]);

    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn a_download_uses_the_builder_of_set_builder() {
    let server = Server::start().await;
    let path = std::env::temp_dir().join(format!("athenna-download-{}.json", Str::uuid()));

    HttpClient::set_builder(HttpClientBuilder::new().header("authorization", "token"));

    let file = HttpClient::download(format!("{}/echo", server.url), &path)
        .await
        .unwrap();

    assert_eq!(file.path, path);
    assert_eq!(file.content, None);
    assert_eq!(
        echo(&std::fs::read(&path).unwrap())["headers"]["authorization"],
        "token"
    );
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn a_download_follows_redirects_and_keeps_the_bytes() {
    let server = Server::start().await;
    let folder = std::env::temp_dir().join(format!("athenna-download-{}", Str::uuid()));
    let download = async |path: &str, name: &str| {
        let file = HttpClient::download(format!("{}{path}", server.url), folder.join(name))
            .await
            .unwrap();

        std::fs::read(file.path).unwrap()
    };

    assert_eq!(
        download("/redirect/302?to=%2Fbinary", "redirect").await,
        [0, 255, 254, 128]
    );
    assert_eq!(download("/gzip", "gzip.txt").await, b"zipped");
    assert_eq!(download("/binary", "binary").await, [0, 255, 254, 128]);
    assert!(download("/empty", "empty.txt").await.is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn a_download_only_replaces_the_file_when_it_ends() {
    let server = Server::start().await;
    let folder = std::env::temp_dir().join(format!("athenna-download-{}", Str::uuid()));
    let path = folder.join("file.txt");
    let download = |route: &str| {
        HttpClientBuilder::new()
            .url(format!("{}{route}", server.url))
            .timeout(100.milliseconds())
            .throw_http_errors(false)
            .download(&path)
    };

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&path, "old").unwrap();

    assert!(matches!(
        download("/status/404").await,
        Err(CommonError::HttpStatus { status: 404, .. })
    ));
    assert!(download("/broken").await.is_err());
    assert!(download("/slow?ms=3000").await.is_err());
    // It stops in the middle of the body, after the partial file was created.
    assert!(download("/stall").await.is_err());

    let files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    assert_eq!(files, ["file.txt"]);

    download("/binary").await.unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), [0, 255, 254, 128]);
    std::fs::remove_dir_all(folder).unwrap();
}
