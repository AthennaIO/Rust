//! What each call of a method with a mock returned, and the bodies that the mock wraps in
//! the tests, so `return_value()` sees them.
#![cfg(feature = "testing")]

use athenna_common::prelude::*;
use athenna_ioc::prelude::*;

#[derive(Debug, Clone, PartialEq)]
struct Order {
    id: u32,
    total: u32,
}

/// A type without `Clone`.
#[derive(Debug, PartialEq)]
struct Ticket(u32);

#[service]
#[derive(Default)]
struct Shop {
    count: u32,
}

#[service]
impl Shop {
    fn price(&self, id: u32) -> u32 {
        id * 10
    }

    fn total(&self, order: &Order) -> u32 {
        order.total
    }

    async fn find(&self, id: u32) -> Result<Order> {
        Ok(Order { id, total: 0 })
    }

    fn ticket(&self, id: u32) -> Ticket {
        Ticket(id)
    }

    fn bump(&mut self, by: u32) -> u32 {
        self.count += by;
        self.count
    }

    fn keep(&self, mut name: String) -> String {
        name.push('!');

        let kept = [name];

        kept.concat()
    }

    fn parse(&self, text: &str) -> Result<u32> {
        if text.is_empty() {
            return Ok(0);
        }

        let number = text
            .parse::<u32>()
            .map_err(|error| Exception::new(error.to_string()))?;

        Ok(number)
    }

    fn nothing(&self, _id: u32) {}

    fn inner(&self, id: u32) -> u32 {
        use std::ops::Add;

        fn double(value: u32) -> u32 {
            value * 2
        }

        double(id).add(1)
    }

    fn pair(&self, (left, right): (u32, u32), _: u32) -> u32 {
        left + right
    }

    fn factorial(&self, number: u32) -> u32 {
        match number {
            0 | 1 => 1,
            _ => number * self.factorial(number - 1),
        }
    }

    async fn length(&self, name: String) -> usize {
        let borrowed = name.as_str();

        tokio::task::yield_now().await;

        borrowed.len()
    }

    #[allow(clippy::panic)]
    fn fail(&self, id: u32) -> u32 {
        if id > 0 {
            panic!("the call fails");
        }

        id
    }
}

#[test]
fn a_spy_keeps_what_the_method_returned() {
    let price = Shop::mock().price().spy();

    Ioc::get::<Shop>().price(7);

    assert_eq!(price.first().return_value::<u32>(), 70);
}

#[test]
fn the_answer_of_the_test_is_what_the_call_returned() {
    let price = Shop::mock().price().returns(5);

    Ioc::get::<Shop>().price(7);

    assert_eq!(price.first().return_value::<u32>(), 5);
}

#[test]
fn the_function_of_returns_with_is_what_the_call_returned() {
    let total = Shop::mock()
        .total()
        .returns_with(|order| order.total + order.id);

    Ioc::get::<Shop>().total(&Order { id: 1, total: 50 });

    assert_eq!(total.first().return_value::<u32>(), 51);
}

#[test]
fn each_call_keeps_its_own_value() {
    let mock = Shop::mock().price();
    let price = mock.spy();

    mock.on_second_call().returns(1);

    let shop = Ioc::get::<Shop>();

    shop.price(2);
    shop.price(3);
    shop.price(4);

    let values: Vec<u32> = price
        .list()
        .iter()
        .map(|call| call.return_value::<u32>())
        .collect();

    assert_eq!(values, [20, 1, 40]);
}

#[test]
fn a_recursive_method_keeps_the_value_of_each_call() {
    let factorial = Shop::mock().factorial().spy();

    assert_eq!(Ioc::get::<Shop>().factorial(4), 24);

    let values: Vec<u32> = factorial
        .list()
        .iter()
        .map(|call| call.return_value::<u32>())
        .collect();

    assert_eq!(values, [24, 6, 2, 1]);
}

#[tokio::test]
async fn an_async_method_keeps_what_its_future_returned() {
    let find = Shop::mock().find().spy();

    let order = Ioc::get::<Shop>().find(3).await.unwrap();

    assert_eq!(order, Order { id: 3, total: 0 });
    assert_eq!(
        find.first().return_value::<Result<Order>>().unwrap(),
        Order { id: 3, total: 0 }
    );
}

#[tokio::test]
async fn an_async_method_may_borrow_across_an_await() {
    let length = Shop::mock().length().spy();
    let shop = Ioc::get::<Shop>();
    let future = shop.length("Ana".to_string());

    fn send<T: Send>(_: &T) {}

    // The future of a method with a mock still goes to another thread.
    send(&future);

    assert_eq!(future.await, 3);
    assert_eq!(length.first().return_value::<usize>(), 3);
}

#[test]
fn a_method_with_mut_self_still_changes_the_service() {
    let bump = Shop::mock().bump().spy();
    let mut shop = Shop::default();

    shop.bump(2);
    shop.bump(3);

    assert_eq!(shop.count, 5);
    assert_eq!(bump.last().return_value::<u32>(), 5);
}

#[test]
fn a_body_may_move_a_mut_argument() {
    let keep = Shop::mock().keep().spy();

    assert_eq!(Ioc::get::<Shop>().keep("Ana".to_string()), "Ana!");
    assert_eq!(keep.first().return_value::<String>(), "Ana!");
}

#[test]
fn a_return_or_a_question_mark_gives_the_value_kept() {
    let parse = Shop::mock().parse().spy();
    let shop = Ioc::get::<Shop>();

    assert_eq!(shop.parse("").unwrap(), 0);
    assert!(shop.parse("seven").is_err());
    assert_eq!(shop.parse("7").unwrap(), 7);

    let calls = parse.list();

    assert_eq!(calls[0].return_value::<Result<u32>>().unwrap(), 0);
    assert!(calls[1].return_value::<Result<u32>>().is_err());
    assert_eq!(calls[2].return_value::<Result<u32>>().unwrap(), 7);
}

#[test]
fn a_method_that_returns_nothing_keeps_nothing() {
    let nothing = Shop::mock().nothing().spy();

    Ioc::get::<Shop>().nothing(1);

    nothing.first().return_value::<()>();
}

#[test]
fn a_body_may_start_with_items() {
    let inner = Shop::mock().inner().spy();

    assert_eq!(Ioc::get::<Shop>().inner(3), 7);
    assert_eq!(inner.first().return_value::<u32>(), 7);
}

#[test]
fn arguments_without_a_name_still_work() {
    let pair = Shop::mock().pair().spy();

    assert_eq!(Ioc::get::<Shop>().pair((1, 2), 3), 3);
    assert_eq!(pair.first().return_value::<u32>(), 3);
}

#[test]
#[should_panic(expected = "its type has no `Clone`")]
fn a_value_without_clone_is_not_kept() {
    let ticket = Shop::mock().ticket().spy();

    assert_eq!(Ioc::get::<Shop>().ticket(2), Ticket(2));

    // `return_value::<Ticket>()` does not compile, so this asks for another type.
    ticket.first().return_value::<u32>();
}

#[test]
#[should_panic(expected = "the call did not return a `alloc::string::String`")]
fn another_type_fails_the_test() {
    let price = Shop::mock().price().spy();

    Ioc::get::<Shop>().price(7);

    price.first().return_value::<String>();
}

#[test]
#[should_panic(expected = "the call did not return: it panicked")]
fn a_call_that_panicked_returned_nothing() {
    let fail = Shop::mock().fail().spy();
    let call = std::panic::catch_unwind(|| Ioc::get::<Shop>().fail(1));

    assert!(call.is_err());

    fail.first().return_value::<u32>();
}

#[test]
fn a_method_without_a_mock_runs_as_always() {
    let shop = Ioc::get::<Shop>();

    assert_eq!(shop.price(7), 70);
    assert_eq!(shop.factorial(5), 120);
}
