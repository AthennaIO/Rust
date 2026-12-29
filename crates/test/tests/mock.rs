//! The tests of `Mock`.

use athenna_common::HttpClient;
use athenna_ioc::prelude::*;
use athenna_test::prelude::*;

#[service]
struct Clock;

#[service]
impl Clock {
    fn hour(&self) -> u32 {
        9
    }

    fn at(&self, city: &str) -> u32 {
        city.len() as u32
    }
}

#[athenna_test::test]
fn restore_all_turns_off_the_mocks_of_the_services() {
    let hour = Clock::mock().hour().returns(12);

    assert_eq!(Ioc::get::<Clock>().hour(), 12);

    Mock::restore_all();

    assert_eq!(Ioc::get::<Clock>().hour(), 9);
    hour.assert_called_once();
}

#[athenna_test::test]
async fn restore_all_turns_off_the_fake_of_the_http_client() {
    let http = HttpClient::fake().with("example.com/*", 200);

    HttpClient::get("https://example.com/users").await.unwrap();
    Mock::restore_all();

    assert!(http.sent().is_empty());
}

#[athenna_test::test]
fn match_any_takes_any_value() {
    let at = Clock::mock().at().returns(12);

    Ioc::get::<Clock>().at("Lima");

    at.assert_called_with(Match::any());
    at.assert_not_called_with("Rio");
}

#[derive(Debug, Clone, PartialEq)]
struct User {
    id: u32,
}

#[service]
struct UserService;

#[service]
impl UserService {
    async fn find_by_id(&self, id: Option<u32>) -> Option<User> {
        id.filter(|id| *id == 1).map(|id| User { id })
    }
}

fn user(id: u32) -> Option<User> {
    Some(User { id })
}

#[athenna_test::test]
async fn with_args_answers_only_the_calls_with_those_arguments() {
    let find = UserService::mock().find_by_id();

    find.with_args(Some(2)).returns(user(2));
    find.with_args(Some(3)).returns(user(3));

    let users = Ioc::get::<UserService>();

    assert_eq!(users.find_by_id(Some(1)).await, user(1));
    assert_eq!(users.find_by_id(Some(2)).await, user(2));
    assert_eq!(users.find_by_id(Some(3)).await, user(3));
    assert_eq!(users.find_by_id(None).await, None);
}

#[athenna_test::test]
async fn on_call_answers_only_some_calls() {
    let find = UserService::mock().find_by_id();

    find.on_second_call().returns(user(2));
    find.on_third_call().returns(user(3));

    let users = Ioc::get::<UserService>();

    assert_eq!(users.find_by_id(Some(1)).await, user(1));
    assert_eq!(users.find_by_id(Some(2)).await, user(2));
    assert_eq!(users.find_by_id(Some(3)).await, user(3));
    assert_eq!(users.find_by_id(None).await, None);
}

#[athenna_test::test]
async fn on_call_counts_from_one() {
    UserService::mock().find_by_id().on_call(4).returns(user(4));

    let users = Ioc::get::<UserService>();

    for _ in 0..3 {
        assert_eq!(users.find_by_id(Some(1)).await, user(1));
    }

    assert_eq!(users.find_by_id(Some(1)).await, user(4));
}

#[athenna_test::test]
async fn match_any_takes_any_argument() {
    UserService::mock()
        .find_by_id()
        .with_args(Match::any())
        .returns(user(2));

    let users = Ioc::get::<UserService>();

    assert_eq!(users.find_by_id(None).await, user(2));
    assert_eq!(users.find_by_id(Some(1)).await, user(2));
}

#[athenna_test::test]
async fn with_args_and_on_call_work_together() {
    let find = UserService::mock().find_by_id();
    let first = find.with_args(Some(1));

    first.on_first_call().returns(user(2));
    first.on_second_call().returns(user(3));
    find.with_args(Some(3)).returns(user(4));

    let users = Ioc::get::<UserService>();

    assert_eq!(users.find_by_id(Some(1)).await, user(2));
    assert_eq!(users.find_by_id(Some(1)).await, user(3));
    assert_eq!(users.find_by_id(Some(1)).await, user(1));
    assert_eq!(users.find_by_id(Some(2)).await, None);
    assert_eq!(users.find_by_id(Some(3)).await, user(4));
}
