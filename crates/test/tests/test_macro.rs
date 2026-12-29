//! The tests of `#[athenna::test]`.

use std::time::Duration;

use athenna_config::prelude::*;

#[athenna_test::test]
fn a_sync_test_runs() {
    assert_eq!(1 + 1, 2);
}

#[athenna_test::test]
async fn an_async_test_runs_in_a_runtime() {
    tokio::task::yield_now().await;

    assert_eq!(tokio::spawn(async { 7 }).await.unwrap(), 7);
}

#[athenna_test::test]
fn the_environment_is_test() {
    assert_eq!(env::<String, _>("APP_ENV", ""), "test");
}

#[athenna_test::test]
async fn a_test_may_return_ok() -> Result<(), std::num::ParseIntError> {
    let number: u32 = "7".parse()?;

    assert_eq!(number, 7);

    Ok(())
}

#[athenna_test::test]
#[should_panic(expected = "the test returned an error: ParseIntError")]
fn a_test_that_returns_an_error_fails() -> Result<(), std::num::ParseIntError> {
    "seven".parse::<u32>()?;

    Ok(())
}

/// An error without `Debug`.
struct Hidden;

#[athenna_test::test]
#[should_panic(expected = "the test returned an error, whose type has no `Debug`")]
fn an_error_without_debug_fails_too() -> Result<(), Hidden> {
    Err(Hidden)
}

#[athenna_test::test]
#[should_panic(expected = "Diff")]
fn assert_eq_shows_a_diff() {
    assert_eq!("Ana", "Lima");
}

#[athenna_test::test]
#[should_panic(expected = "assertion failed: `(left != right)`")]
fn assert_ne_shows_both_values() {
    assert_ne!("Ana", "Ana");
}

async fn company() -> String {
    "Lima".to_string()
}

async fn port() -> Result<u16, std::num::ParseIntError> {
    "3000".parse()
}

async fn broken() -> Result<u16, std::num::ParseIntError> {
    "port".parse()
}

static PREPARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

async fn prepare() {
    PREPARED.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[athenna_test::test(setup = company)]
async fn the_test_receives_the_setup(company: String) {
    assert_eq!(company, "Lima");
}

#[athenna_test::test(setup = port)]
fn the_test_receives_what_is_inside_the_ok(port: u16) {
    assert_eq!(port, 3000);
}

#[athenna_test::test(setup = prepare)]
fn the_setup_runs_before_a_test_without_arguments() {
    assert!(PREPARED.load(std::sync::atomic::Ordering::SeqCst));
}

#[athenna_test::test(setup = company)]
fn the_test_may_ignore_the_setup() {
    assert_eq!(1, 1);
}

#[athenna_test::test(setup = broken)]
#[should_panic(expected = "the setup returned an error: ParseIntError")]
fn a_setup_that_returns_an_error_fails_the_test(_port: u16) {}

#[athenna_test::test]
#[case(2, 4)]
#[case(3, 6)]
#[case(0, 0)]
fn doubles(value: u32, expected: u32) {
    assert_eq!(value * 2, expected);
}

#[athenna_test::test(setup = company)]
#[case("Ana")]
#[case("Rio")]
async fn a_case_comes_after_the_setup(company: String, name: &str) {
    assert_eq!(format!("{name} {company}").split(' ').count(), 2);
}

#[athenna_test::test]
#[case(1)]
#[case(2)]
#[should_panic(expected = "assertion failed")]
fn each_case_keeps_the_attributes(value: u32) {
    assert!(value > 2);
}

#[athenna_test::test(timeout = Duration::from_millis(20))]
#[should_panic(expected = "the test took longer than 20ms")]
async fn a_test_that_waits_too_long_fails() {
    tokio::time::sleep(Duration::from_secs(5)).await;
}

#[athenna_test::test(timeout = Duration::from_millis(20))]
#[should_panic(expected = "the test took longer than 20ms")]
fn a_test_that_blocks_too_long_fails_too() {
    std::thread::sleep(Duration::from_secs(5));
}

#[athenna_test::test(timeout = Duration::from_secs(5))]
async fn a_test_within_the_timeout_passes() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

#[athenna_test::test(timeout = Duration::from_secs(5))]
#[should_panic(expected = "the panic of the test")]
fn a_panic_inside_the_timeout_keeps_its_message() {
    panic!("the panic of the test");
}

#[athenna_test::test]
#[ignore = "shows that `#[ignore]` works"]
fn an_ignored_test() {
    panic!("it never runs");
}

#[athenna_test::test(setup = company)]
fn a_test_that_is_not_async_may_start_its_own_runtime(company: String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();

    assert_eq!(runtime.block_on(async { company.len() }), 4);
}

fn helper() -> u32 {
    1
}

mod nested {
    fn helper() -> u32 {
        2
    }

    #[athenna_test::test]
    #[case(1)]
    fn super_is_the_module_where_the_test_was_written(expected: u32) {
        assert_eq!(super::helper(), expected);
        assert_eq!(helper(), 2);
    }
}

#[test]
fn the_file_env_test_is_read_before_the_test() {
    let folder = std::env::temp_dir().join(format!("athenna-test-env-{}", std::process::id()));

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(".env.test"), "GREETING=hello from the file\n").unwrap();
    std::env::set_current_dir(&folder).unwrap();

    // What `#[athenna::test]` calls first.
    athenna_test::__private::run(None, || {
        assert_eq!(env::<String, _>("APP_ENV", ""), "test");
        assert_eq!(env::<String, _>("GREETING", ""), "hello from the file");
    });

    std::fs::remove_dir_all(&folder).unwrap();
}
