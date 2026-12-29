//! Replacing the methods of services in tests.
#![cfg(feature = "testing")]

use athenna_common::prelude::*;
use athenna_ioc::prelude::*;

#[service]
struct Users;

#[service]
impl Users {
    async fn find(&self, id: u32) -> Result<String> {
        Ok(format!("user {id}"))
    }

    fn name(&self, first: &str, last: &str) -> String {
        format!("{first} {last}")
    }

    fn save(&self, _password: Secret<String>, _raw: Raw) {}

    fn first_name<'a>(&self, name: &'a str) -> &'a str {
        name.split(' ').next().unwrap_or(name)
    }

    fn total() -> u32 {
        10
    }

    fn summary(&self) -> String {
        format!("{} users", Self::total())
    }

    fn page(&self, (from, to): (u32, u32), _: bool) -> Vec<u32> {
        (from..to).collect()
    }

    #[allow(clippy::needless_lifetimes)]
    fn initials<'a>(&self, name: &'a str) -> String {
        name.split(' ')
            .filter_map(|part| part.chars().next())
            .collect()
    }
}

/// A type without `Debug`.
struct Raw;

#[service]
struct Report {
    users: Inject<Users>,
}

#[tokio::test]
async fn resolve_replaces_an_async_method() {
    let find = Users::mock().find().resolve("Ana".to_string());

    assert_eq!(Ioc::get::<Users>().find(7).await.unwrap(), "Ana");
    assert_eq!(find.count(), 1);
    assert_eq!(find.list()[0].args(), [Some("7".to_string())]);
}

#[tokio::test]
async fn reject_makes_the_method_fail_each_time() {
    Users::mock()
        .find()
        .reject(Exception::new("the API is down").status(503));

    let users = Ioc::get::<Users>();

    for _ in 0..2 {
        let error = users.find(7).await.unwrap_err();

        assert_eq!(error.message, "the API is down");
        assert_eq!(error.status, 503);
    }
}

#[test]
fn returns_replaces_a_method_with_references() {
    let name = Users::mock().name().returns("Fake Name".to_string());

    assert_eq!(Ioc::get::<Users>().name("Ana", "Lima"), "Fake Name");
    assert_eq!(
        name.list()[0].args(),
        [Some("\"Ana\"".to_string()), Some("\"Lima\"".to_string())]
    );
}

#[test]
fn the_mock_reaches_every_value_of_the_service() {
    Users::mock().name().returns("Fake Name".to_string());

    let report = Ioc::get::<Report>();

    assert_eq!(report.users.name("Ana", "Lima"), "Fake Name");
    assert_eq!(Users.name("Ana", "Lima"), "Fake Name");
}

#[test]
fn a_method_without_receiver_can_be_replaced() {
    Users::mock().total().returns(99);

    assert_eq!(Ioc::get::<Users>().summary(), "99 users");
}

#[test]
fn an_argument_without_debug_is_none_and_a_secret_is_hidden() {
    let save = Users::mock().save().returns(());

    Users.save(Secret::new("sentinel-7f3a".to_string()), Raw);

    assert_eq!(save.list()[0].args(), [Some("***".to_string()), None]);
}

#[test]
fn a_method_that_returns_a_reference_is_not_replaced() {
    assert_eq!(Users.first_name("Ana Lima"), "Ana");
}

#[test]
fn spy_keeps_the_method_and_counts_the_calls() {
    let name = Users::mock().name().spy();

    assert_eq!(Users.name("Ana", "Lima"), "Ana Lima");
    assert_eq!(name.count(), 1);
}

#[test]
fn restore_puts_the_method_back() {
    let name = Users::mock().name().returns("Fake Name".to_string());

    name.restore();

    assert_eq!(Users.name("Ana", "Lima"), "Ana Lima");
}

#[test]
fn a_new_mock_replaces_the_old_one_and_restoring_the_old_keeps_it() {
    let old = Users::mock().name().returns("Old".to_string());
    let new = Users::mock().name().returns("New".to_string());

    assert_eq!(old.count(), 0);

    old.restore();

    assert_eq!(Users.name("Ana", "Lima"), "New");
    assert_eq!(new.count(), 1);
}

#[test]
fn each_method_has_its_own_mock() {
    let name = Users::mock().name().returns("Fake Name".to_string());

    assert_eq!(Users.summary(), "10 users");
    assert_eq!(name.count(), 0);
}

#[service]
struct Calculator;

#[service]
impl Calculator {
    fn add(&self, a: u32, b: u32) -> u32 {
        a + b
    }
}

/// A facade: functions that call the service.
struct Sum;

impl Sum {
    fn add(a: u32, b: u32) -> u32 {
        Ioc::get::<Calculator>().add(a, b)
    }
}

#[test]
fn mocking_the_service_mocks_its_facade() {
    let add = Calculator::mock().add().returns(100);

    assert_eq!(Sum::add(1, 2), 100);

    add.restore();

    assert_eq!(Sum::add(1, 2), 3);
}

#[test]
fn an_argument_without_a_name_is_none() {
    let page = Users::mock().page().returns(vec![1]);

    assert_eq!(Users.page((0, 5), true), [1]);
    assert_eq!(page.list()[0].args(), [None, None]);
}

#[test]
fn a_method_with_a_lifetime_that_returns_its_own_value_can_be_replaced() {
    Users::mock().initials().returns("XY".to_string());

    assert_eq!(Users.initials("Ana Lima"), "XY");
}

#[test]
#[allow(deprecated)]
fn a_method_that_cannot_be_replaced_says_why() {
    let _: athenna_ioc::mock::NotReplaceable = Users::mock().first_name();
}
