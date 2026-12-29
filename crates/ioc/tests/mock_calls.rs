//! The calls of a replaced method: their arguments, the answers for each call and the
//! asserts.
#![cfg(feature = "testing")]

use std::borrow::Cow;

use athenna_common::prelude::*;
use athenna_ioc::mock::Match;
use athenna_ioc::prelude::*;

#[derive(Debug, Clone, PartialEq)]
struct Order {
    id: u32,
    total: u32,
}

/// A type without `Clone`.
#[derive(Debug)]
struct Ticket(u32);

#[service]
struct Shop;

#[service]
impl Shop {
    fn charge(&self, order: &Order, note: &str) -> u32 {
        order.total + note.len() as u32
    }

    fn keep(&self, order: Order, ticket: Ticket) -> u32 {
        order.id + ticket.0
    }

    async fn find(&self, id: u32) -> Result<Order> {
        Ok(Order { id, total: 0 })
    }

    fn label(&self, name: Cow<str>, nickname: Option<&str>) -> String {
        format!("{name} {nickname:?}")
    }

    fn tag(&self, #[mock(text)] name: Cow<str>) -> String {
        name.into_owned()
    }

    fn total(count: u32) -> u32 {
        count * 10
    }

    fn first<'a>(&self, name: &'a str, _other: &'a str) -> String {
        name.to_string()
    }

    fn same(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }

    fn pay(&self) {}

    fn ship(&self) {}

    fn price(&self, id: u32) -> u32 {
        id
    }
}

#[test]
fn an_argument_is_read_with_its_type() {
    let charge = Shop::mock().charge().returns(0);

    Shop.charge(&Order { id: 7, total: 50 }, "first");

    let order = charge.first().arg::<Order>(0);

    assert_eq!(order.total, 50);
    assert_eq!(charge.first().arg::<String>(1), "first");
    assert_eq!(charge.first().args()[1], Some("\"first\"".to_string()));
}

#[test]
fn an_argument_received_by_value_is_kept_when_it_can_be_cloned() {
    let keep = Shop::mock().keep().returns(0);

    Shop.keep(Order { id: 1, total: 2 }, Ticket(3));

    assert_eq!(keep.first().arg::<Order>(0), Order { id: 1, total: 2 });
    assert_eq!(keep.first().args()[1], Some("Ticket(3)".to_string()));
}

#[test]
#[should_panic(expected = "the argument 1 was not kept")]
fn an_argument_without_clone_says_why_it_was_not_kept() {
    let keep = Shop::mock().keep().returns(0);

    Shop.keep(Order { id: 1, total: 2 }, Ticket(3));

    keep.first().arg::<Order>(1);
}

#[test]
#[should_panic(expected = "the argument 0 is not a `alloc::string::String`")]
fn reading_an_argument_with_another_type_says_so() {
    let charge = Shop::mock().charge().returns(0);

    Shop.charge(&Order { id: 7, total: 50 }, "first");

    charge.first().arg::<String>(0);
}

#[test]
fn a_type_that_borrows_keeps_only_its_text() {
    let label = Shop::mock().label().returns("fake".to_string());
    let tag = Shop::mock().tag().returns("fake".to_string());

    assert_eq!(Shop.label(Cow::Borrowed("Ana"), Some("Lima")), "fake");
    assert_eq!(Shop.tag(Cow::Borrowed("Ana")), "fake");
    assert_eq!(
        label.first().args(),
        [
            Some("\"Ana\"".to_string()),
            Some("Some(\"Lima\")".to_string())
        ]
    );
    assert_eq!(tag.first().args(), [Some("\"Ana\"".to_string())]);
}

#[test]
fn returns_with_receives_the_arguments() {
    let charge = Shop::mock()
        .charge()
        .returns_with(|order, note| order.total * 2 + note.len() as u32);

    assert_eq!(Shop.charge(&Order { id: 7, total: 50 }, "ab"), 102);
    charge.assert_called_once();
}

#[test]
fn returns_with_receives_arguments_with_a_lifetime_and_self() {
    Shop::mock()
        .first()
        .returns_with(|name, other| format!("{name}+{other}"));
    Shop::mock().same().returns_with(|_other| true);

    assert_eq!(Shop.first("Ana", "Lima"), "Ana+Lima");
    assert!(Shop.same(&Shop));
}

#[test]
fn returns_with_works_without_receiver_and_in_an_async_method() {
    Shop::mock().total().returns_with(|count| count + 1);
    Shop::mock()
        .find()
        .returns_with(|id| Ok(Order { id, total: 99 }));

    assert_eq!(Shop::total(4), 5);

    let order = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(Shop.find(3))
        .unwrap();

    assert_eq!(order, Order { id: 3, total: 99 });
}

#[test]
fn each_call_may_have_its_own_answer_and_the_first_is_one() {
    let charge = Shop::mock().charge();

    charge.on_first_call().returns(1);
    charge.on_call(3).returns(3);

    let calls = charge.returns(100);

    let order = Order { id: 1, total: 0 };
    let answers: Vec<u32> = (0..4).map(|_| Shop.charge(&order, "")).collect();

    assert_eq!(answers, [1, 100, 3, 100]);
    calls.assert_called_times(4);
}

#[test]
fn a_call_without_an_answer_runs_the_method() {
    Shop::mock().charge().on_second_call().returns(0);

    let order = Order { id: 1, total: 5 };

    assert_eq!(Shop.charge(&order, "ab"), 7);
    assert_eq!(Shop.charge(&order, "ab"), 0);
    assert_eq!(Shop.charge(&order, "ab"), 7);
}

#[test]
fn with_args_answers_only_the_calls_with_those_arguments() {
    let order = Order { id: 1, total: 5 };
    let charge = Shop::mock().charge();

    charge.with_args(Match::any(), "vip").returns(0);
    charge.with_args(order.clone(), "free").returns(1);

    assert_eq!(Shop.charge(&order, "vip"), 0);
    assert_eq!(Shop.charge(&order, "free"), 1);
    assert_eq!(Shop.charge(&order, "ab"), 7);
}

#[test]
fn the_asserts_compare_the_arguments_by_their_text() {
    let charge = Shop::mock().charge().returns(0);
    let order = Order { id: 7, total: 50 };

    Shop.charge(&order, "first");
    Shop.charge(&order, "second");

    charge.assert_called_times(2);
    charge.assert_called_with(order.clone(), "first");
    charge.assert_called_with(Match::any(), String::from("second"));
    charge.assert_called_with_match(Match::any(), Match::any());
    charge.assert_called_times_with(2, &order, "second");
    charge.assert_not_called_with(order.clone(), "third");
    charge.assert_not_called_with_match(Match::any(), "third");
}

#[test]
fn assert_called_once_with_needs_one_call() {
    let charge = Shop::mock().charge().returns(0);

    Shop.charge(&Order { id: 7, total: 50 }, "first");

    charge.assert_called_once_with(Order { id: 7, total: 50 }, "first");
}

#[test]
#[should_panic(
    expected = "`Shop::charge` was never called with (Order { id: 1, total: 1 }, \"first\")\n  call 1: (Order { id: 7, total: 50 }, \"first\")"
)]
fn a_failed_assert_lists_the_calls() {
    let charge = Shop::mock().charge().returns(0);

    Shop.charge(&Order { id: 7, total: 50 }, "first");

    charge.assert_called_with(Order { id: 1, total: 1 }, "first");
}

#[test]
#[should_panic(expected = "`Shop::charge` was called once, and not 0 times")]
fn assert_not_called_fails_after_a_call() {
    let charge = Shop::mock().charge().returns(0);

    Shop.charge(&Order { id: 7, total: 50 }, "first");

    charge.assert_not_called();
}

#[test]
#[should_panic(expected = "`Shop::charge` was never called")]
fn first_fails_when_there_is_no_call() {
    Shop::mock().charge().returns(0).first();
}

#[test]
fn the_order_of_the_calls_of_two_methods() {
    let pay = Shop::mock().pay().returns(());
    let ship = Shop::mock().ship().returns(());

    pay.assert_not_called_before(&ship);
    pay.assert_not_called_after(&ship);

    Shop.pay();
    Shop.ship();

    pay.assert_called_before(&ship);
    ship.assert_called_after(&pay);
    ship.assert_not_called_before(&pay);
    pay.assert_not_called_after(&ship);
}

#[test]
#[should_panic(expected = "`Shop::ship` was not called before `Shop::pay`")]
fn assert_called_before_fails_in_the_other_order() {
    let pay = Shop::mock().pay().returns(());
    let ship = Shop::mock().ship().returns(());

    Shop.pay();
    Shop.ship();

    ship.assert_called_before(&pay);
}

#[test]
fn an_answer_may_call_another_mock() {
    Shop::mock().total().returns(5);
    Shop::mock()
        .charge()
        .returns_with(|order, _note| order.total + Shop::total(1));

    assert_eq!(Shop.charge(&Order { id: 1, total: 1 }, ""), 6);
}

#[test]
fn restore_all_puts_back_every_method() {
    Shop::mock().total().returns(5);
    Shop::mock().pay().returns(());

    athenna_ioc::mock::restore_all();

    assert_eq!(Shop::total(1), 10);
}

#[test]
fn on_call_after_with_args_counts_only_the_calls_with_those_arguments() {
    let price = Shop::mock().price();
    let of_seven = price.with_args(7);

    of_seven.on_first_call().returns(2);
    of_seven.on_second_call().returns(3);
    price.with_args(9).returns(4);

    let shop = Ioc::get::<Shop>();

    assert_eq!(shop.price(7), 2);
    assert_eq!(shop.price(1), 1);
    assert_eq!(shop.price(7), 3);
    assert_eq!(shop.price(7), 7);
    assert_eq!(shop.price(9), 4);
}

#[service]
struct Grades;

#[service]
impl Grades {
    // The names that the code of the mock uses inside the method.
    fn grade(&self, answer: &str, reply: u32, value: u32) -> u32 {
        answer.len() as u32 + reply + value
    }

    #[cfg(any())]
    fn removed(&self) -> u32 {
        0
    }
}

#[test]
fn an_argument_may_have_the_names_that_the_mock_uses() {
    Grades::mock()
        .grade()
        .returns_with(|answer, reply, value| answer.len() as u32 * 100 + reply + value);

    assert_eq!(Ioc::get::<Grades>().grade("abc", 2, 1), 303);
}

#[test]
fn with_args_after_on_call_keeps_the_number_of_the_call() {
    let price = Shop::mock().price();

    price.on_second_call().with_args(7).returns(100);

    let shop = Ioc::get::<Shop>();

    assert_eq!(shop.price(7), 7);
    assert_eq!(shop.price(7), 100);
}

#[test]
fn spy_on_one_call_runs_the_method_even_with_an_answer_for_every_call() {
    let price = Shop::mock().price();

    price.returns(100);
    price.on_second_call().spy();
    price.with_args(9).spy();

    let shop = Ioc::get::<Shop>();

    assert_eq!(shop.price(1), 100);
    assert_eq!(shop.price(2), 2);
    assert_eq!(shop.price(9), 9);
}

#[test]
#[should_panic(expected = "the calls are counted from 1")]
fn on_call_zero_says_the_calls_start_at_one() {
    let _ = Shop::mock().price().on_call(0);
}

#[test]
fn two_handles_of_the_same_method_compare_their_order_without_waiting() {
    let pay = Shop::mock().pay();
    let first = pay.on_first_call().returns(());
    let rest = pay.returns(());

    Shop.pay();
    Shop.pay();

    // Both handles see the same two calls.
    first.assert_called_before(&rest);
    first.assert_called_after(&rest);
}
