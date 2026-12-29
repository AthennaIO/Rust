//! A service whose creation needs itself stops the program with the chain of services.
//! Each case runs in a child process, because it aborts.

use std::process::Command;

use athenna_ioc::prelude::*;

struct Left;
struct Right;

#[service]
fn left() -> Left {
    Ioc::get::<Right>();
    Left
}

#[service]
fn right() -> Right {
    Ioc::get::<Left>();
    Right
}

#[test]
fn a_service_that_needs_itself_stops_with_the_chain() {
    if std::env::var("ATHENNA_IOC_CHILD").is_ok() {
        Ioc::get::<Left>();
        return;
    }

    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "a_service_that_needs_itself_stops_with_the_chain",
            "--exact",
            "--nocapture",
        ])
        .env("ATHENNA_IOC_CHILD", "1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(stderr.contains("needs itself to be created"), "{stderr}");
    assert!(
        stderr.contains("recursion::Left -> recursion::Right -> recursion::Left"),
        "{stderr}"
    );
}
