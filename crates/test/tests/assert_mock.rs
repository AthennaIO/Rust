//! The asserts of the calls of a mock, as `AssertMockTest` of Node.js.

use athenna_ioc::prelude::*;

#[derive(Debug, Clone, PartialEq)]
struct User {
    id: u32,
    name: String,
}

#[service]
struct UserService;

#[service]
impl UserService {
    async fn find(&self) -> Vec<User> {
        vec![User {
            id: 1,
            name: "Ana".to_string(),
        }]
    }

    async fn find_by_id(&self, id: u32) -> Option<User> {
        self.find().await.into_iter().find(|user| user.id == id)
    }

    fn find_sync(&self) -> Vec<User> {
        vec![User {
            id: 1,
            name: "Ana".to_string(),
        }]
    }
}

fn users() -> Inject<UserService> {
    Ioc::get::<UserService>()
}

#[athenna_test::test]
async fn assert_called_passes_after_a_call() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called();
}

#[athenna_test::test]
fn assert_not_called_passes_without_a_call() {
    let spy = UserService::mock().find_by_id().spy();

    spy.assert_not_called();
}

#[athenna_test::test]
async fn assert_called_once_passes_after_one_call() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_once();
    assert_eq!(spy.count(), 1);
}

#[athenna_test::test]
async fn assert_called_times_counts_the_calls() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_times(1);
    assert_eq!(spy.count(), 1);
}

#[athenna_test::test]
async fn assert_called_with_finds_the_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with(1);
}

#[athenna_test::test]
async fn assert_called_with_match_finds_the_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with_match(1);
}

#[athenna_test::test]
async fn assert_not_called_with_passes_for_other_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with(1);
    spy.assert_not_called_with(2);
}

#[athenna_test::test]
async fn assert_not_called_with_match_passes_for_other_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with_match(1);
    spy.assert_not_called_with_match(2);
}

#[athenna_test::test]
#[should_panic(expected = "was never called with (2)")]
async fn assert_called_with_fails_for_other_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with(2);
}

#[athenna_test::test]
#[should_panic(expected = "was never called with (2)")]
async fn assert_called_with_match_fails_for_other_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_with_match(2);
}

#[athenna_test::test]
#[should_panic(expected = "was called with (1)")]
async fn assert_not_called_with_fails_for_the_same_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_not_called_with(1);
}

#[athenna_test::test]
#[should_panic(expected = "was called with (1)")]
async fn assert_not_called_with_match_fails_for_the_same_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_not_called_with_match(1);
}

#[athenna_test::test]
async fn assert_called_once_with_passes_after_one_call() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_once_with(1);
}

#[athenna_test::test]
#[should_panic(expected = "was called 2 times")]
async fn assert_called_once_with_fails_after_two_calls() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;
    users().find_by_id(1).await;

    spy.assert_called_once_with(1);
}

#[athenna_test::test]
async fn assert_called_times_with_counts_the_calls_with_the_arguments() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    spy.assert_called_times_with(1, 1);
}

#[athenna_test::test]
#[should_panic(expected = "2 times")]
async fn assert_called_times_with_fails_after_more_calls() {
    let spy = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;
    users().find_by_id(1).await;

    spy.assert_called_times_with(1, 1);
}

#[athenna_test::test]
async fn assert_called_before_passes_for_the_first_method() {
    let find = UserService::mock().find().spy();
    let find_by_id = UserService::mock().find_by_id().spy();

    users().find().await;
    users().find_by_id(1).await;

    find.assert_called_before(&find_by_id);
}

#[athenna_test::test]
async fn assert_not_called_before_passes_for_the_last_method() {
    let find = UserService::mock().find().spy();
    let find_sync = UserService::mock().find_sync().spy();

    users().find().await;
    users().find_sync();

    find_sync.assert_not_called_before(&find);
}

#[athenna_test::test]
async fn assert_called_after_passes_for_a_call_inside_another() {
    let find = UserService::mock().find().spy();
    let find_by_id = UserService::mock().find_by_id().spy();

    // `find_by_id()` calls `find()`, so `find()` is called after it starts.
    users().find_by_id(1).await;

    find.assert_called_after(&find_by_id);
}

#[athenna_test::test]
async fn assert_not_called_after_passes_for_the_outer_call() {
    let find = UserService::mock().find().spy();
    let find_by_id = UserService::mock().find_by_id().spy();

    users().find_by_id(1).await;

    find_by_id.assert_not_called_after(&find);
}
