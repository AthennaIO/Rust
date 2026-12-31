//! `Ignite`, its routes and its options.
#![allow(clippy::unwrap_used)]

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_core::prelude::*;
use athenna_http::prelude::*;

#[routes]
fn http() {
    Route::get("/ping", async |ctx: Context| ctx.response.send("pong"));
}

#[routes(console)]
fn console() {
    Artisan::route("ping", async |_command| Ok(()));
}

#[athenna_test::test(http)]
async fn the_routes_of_http_answer_in_a_test() {
    TestRequest::new()
        .get("/ping")
        .await
        .assert_status_code(200);
}

#[athenna_test::test(http)]
async fn the_commands_of_the_routes_are_registered() {
    assert!(Artisan::has_command("ping"));
}

#[athenna_test::test]
async fn a_unit_test_registers_no_route() {
    assert!(!Artisan::has_command("ping"));
}

#[athenna_test::test]
async fn an_ignite_without_an_application_fails() {
    let error = Ignite::new().await.unwrap_err();

    assert_eq!(error.code, "E_NO_APPLICATION");
}

#[athenna_test::test]
async fn a_change_of_the_configuration_stays_after_the_first_boot() {
    Ignite::new().fire().await.unwrap();
    Config::set("app.name", "Orders").unwrap();
    Ignite::new().fire().await.unwrap();

    assert_eq!(Config::get::<App>().name, "Orders");
}

#[athenna_test::test]
async fn the_folders_of_rc_go_to_path() {
    Ignite::new().fire().await.unwrap();
    Config::set("rc.directories", json!({ "views": "templates" })).unwrap();

    Ignite::new().fire().await.unwrap();

    assert_eq!(Path::views(""), Path::pwd("templates"));
}

#[athenna_test::test]
async fn a_folder_of_rc_that_path_does_not_know_fails() {
    Ignite::new().fire().await.unwrap();
    Config::set("rc.directories", json!({ "viewz": "templates" })).unwrap();

    let error = Ignite::new().fire().await.unwrap_err();

    assert_eq!(error.code, "E_RC_DIRECTORY");
}

#[cfg(unix)]
#[athenna_test::test(timeout = 60.seconds())]
async fn the_server_listens_on_the_host_and_port_of_ignite() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::signal::unix::{SignalKind, signal};

    // A SIGTERM sent before the server waits for it must not stop the test.
    let _terminate = signal(SignalKind::terminate()).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let server = tokio::spawn(async move {
        Ignite::new()
            .boot_logs(false)
            .http_server()
            .host("127.0.0.1")
            .port(port)
            .await
    });

    let mut answer = String::new();

    for _ in 0..200 {
        if let Ok(mut stream) = tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
            stream
                .write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            stream.read_to_string(&mut answer).await.unwrap();
            break;
        }

        tokio::time::sleep(50.milliseconds()).await;
    }

    assert!(answer.ends_with("pong"), "{answer}");
    assert_eq!(Config::get::<athenna_config::Rc>().environments, ["http"]);

    while !server.is_finished() {
        std::process::Command::new("kill")
            .args(["-s", "TERM", &std::process::id().to_string()])
            .status()
            .unwrap();
        tokio::time::sleep(100.milliseconds()).await;
    }

    server.await.unwrap().unwrap();
}
