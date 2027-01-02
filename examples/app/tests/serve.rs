//! `app serve`: the server, until a signal.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::time::{Duration, Instant};

use support::{Running, app, free_port, get};

fn serve(port: u16) -> Running {
    let mut command = app(&["serve"]);

    command
        .env("HOST", "127.0.0.1")
        .env("PORT", port.to_string());

    let mut running = Running::start(command);

    running.wait_for("Http server started on");
    running
}

#[test]
fn serve_answers_and_stops_gracefully_at_sigterm() {
    let port = free_port();
    let mut running = serve(port);

    assert_eq!(get(port, "/health"), (200, "ok".to_string()));
    assert!(get(port, "/greeting").1.contains("Hello from .env"));

    let slow = std::thread::spawn(move || get(port, "/slow?ms=700"));

    std::thread::sleep(Duration::from_millis(200));
    running.signal("TERM");

    // The request that was running ends before the program.
    assert_eq!(slow.join().unwrap(), (200, "done".to_string()));
    assert!(running.wait(Duration::from_secs(30)).success());

    // The providers of Athenna boot first and shut down last.
    assert!(
        running.position("LoggerProvider successfully booted")
            < running.position("AppProvider successfully booted")
    );
    assert!(
        running.position("AppProvider successfully booted")
            < running.position("Http server started on 127.0.0.1")
    );
    assert!(
        running.position("AppProvider shutdown")
            < running.position("LoggerProvider successfully shutdown")
    );
}

#[test]
fn ctrl_c_stops_gracefully_too() {
    let port = free_port();
    let mut running = serve(port);

    running.signal("INT");

    assert!(running.wait(Duration::from_secs(30)).success());
    running.position("AppProvider successfully shutdown");
}

#[test]
fn a_second_ctrl_c_exits_at_once() {
    let port = free_port();
    let mut running = serve(port);

    std::thread::spawn(move || get(port, "/slow?ms=20000"));
    std::thread::sleep(Duration::from_millis(200));
    running.signal("INT");
    std::thread::sleep(Duration::from_millis(300));

    let started = Instant::now();

    running.signal("INT");

    assert_eq!(running.wait(Duration::from_secs(10)).code(), Some(130));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_port_in_use_stops_the_program_and_shuts_down_its_providers() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut command = app(&["serve"]);

    command
        .env("HOST", "127.0.0.1")
        .env("PORT", port.to_string());

    let mut running = Running::start(command);

    assert_eq!(running.wait(Duration::from_secs(30)).code(), Some(1));
    // The error goes to the standard error and the log of the provider to the standard
    // output, which two threads read: their order here is not the order of the program.
    running.position("cannot listen");
    running.position("AppProvider shutdown");
}

#[test]
fn a_panic_in_a_request_is_written_once_with_its_place() {
    let port = free_port();
    let mut running = serve(port);

    assert_eq!(get(port, "/orders/7").0, 500);
    assert_eq!(get(port, "/health"), (200, "ok".to_string()));

    running.signal("TERM");
    assert!(running.wait(Duration::from_secs(30)).success());

    let panics: Vec<&String> = running
        .seen
        .iter()
        .filter(|line| line.contains("index out of bounds"))
        .collect();

    assert_eq!(panics.len(), 1, "{:#?}", running.seen);
    assert!(panics[0].contains("src/routes/http.rs:"), "{}", panics[0]);
    assert!(
        !running
            .seen
            .iter()
            .any(|line| line.contains("The request stopped")),
        "{:#?}",
        running.seen
    );
}
