//! Services, injection, lifetimes and instances.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use athenna_config::prelude::*;
use athenna_ioc::prelude::*;

#[service]
#[derive(Debug)]
struct Users;

impl Users {
    fn name(&self, id: u32) -> String {
        format!("user {id}")
    }
}

#[service]
struct Greeter {
    users: Inject<Users>,
}

impl Greeter {
    fn greet(&self, id: u32) -> String {
        format!("Hello, {}!", self.users.name(id))
    }
}

#[test]
fn injects_a_service_into_another() {
    assert_eq!(Ioc::get::<Greeter>().greet(1), "Hello, user 1!");
}

static COUNTERS_CREATED: AtomicUsize = AtomicUsize::new(0);

struct Counter {
    number: usize,
}

#[service]
fn counter() -> Counter {
    Counter {
        number: COUNTERS_CREATED.fetch_add(1, Ordering::SeqCst),
    }
}

#[test]
fn a_service_is_created_once_and_shared() {
    let first = Ioc::get::<Counter>().number;
    let second = Ioc::get::<Counter>().number;

    assert_eq!(first, second);
    assert_eq!(COUNTERS_CREATED.load(Ordering::SeqCst), 1);
}

static TICKETS_CREATED: AtomicUsize = AtomicUsize::new(0);

struct Ticket {
    number: usize,
}

#[service(transient)]
fn ticket() -> Ticket {
    Ticket {
        number: TICKETS_CREATED.fetch_add(1, Ordering::SeqCst),
    }
}

#[service]
struct Desk {
    first: Inject<Ticket>,
    second: Inject<Ticket>,
}

#[test]
fn a_transient_service_is_new_each_time() {
    let first = Ioc::get::<Ticket>().number;
    let second = Ioc::get::<Ticket>().number;
    let desk = Ioc::get::<Desk>();

    assert_ne!(first, second);
    assert_ne!(desk.first.number, desk.second.number);
    // Each field keeps its value: it is created on its first use, not on every use.
    assert_eq!(desk.first.number, desk.first.number);
}

#[service]
struct Orders {
    payments: Inject<Payments>,
}

impl Orders {
    fn total(&self) -> u32 {
        10
    }

    fn charge(&self) -> String {
        self.payments.charge(self.total())
    }
}

#[service]
struct Payments {
    orders: Inject<Orders>,
}

impl Payments {
    fn charge(&self, amount: u32) -> String {
        format!("charged {amount}")
    }

    fn refund(&self) -> String {
        format!("refunded {}", self.orders.total())
    }
}

#[test]
fn two_services_may_receive_each_other() {
    assert_eq!(Ioc::get::<Orders>().charge(), "charged 10");
    assert_eq!(Ioc::get::<Payments>().refund(), "refunded 10");
}

#[service]
struct Mailer {
    #[value("app.name")]
    from: String,

    #[value("app.mailer.retries", default = 3)]
    retries: u32,

    #[value("app.key")]
    key: Option<Secret<String>>,

    app: Section<App>,
}

#[test]
fn reads_the_configuration() {
    let mailer = Ioc::get::<Mailer>();

    assert_eq!(mailer.from, "Athenna");
    assert_eq!(mailer.retries, 3);
    assert!(mailer.key.is_none());
    assert_eq!(mailer.app.locale, "en");
}

#[test]
fn a_service_reads_the_configuration_when_it_is_created() {
    Config::set("app.name", "Billing").unwrap();

    assert_eq!(Ioc::get::<Mailer>().from, "Billing");
}

#[test]
fn a_service_keeps_the_values_it_read() {
    let before = Ioc::get::<Mailer>();

    Config::set("app.name", "Billing").unwrap();

    assert_eq!(before.from, "Athenna");
    assert_eq!(Ioc::get::<Mailer>().from, "Athenna");
}

#[test]
fn every_value_of_the_services_exists() {
    Ioc::check().unwrap();
}

#[service]
struct Prices {
    #[value("app.prices.fee", default = 5)]
    fee: u32,
}

#[test]
fn an_instance_replaces_the_service() {
    let fake = Ioc::instance(Prices { fee: 9 });

    assert_eq!(fake.fee, 9);
    assert_eq!(Ioc::get::<Prices>().fee, 9);
}

#[test]
fn an_instance_replaces_a_transient_service_too() {
    Ioc::instance(Ticket { number: 99 });

    assert_eq!(Ioc::get::<Ticket>().number, 99);
    assert_eq!(Ioc::get::<Ticket>().number, 99);
}

#[test]
fn who_received_the_service_keeps_it_after_an_instance() {
    let before = Ioc::get::<Prices>();

    Ioc::instance(Prices { fee: 9 });

    assert_eq!(before.fee, 5);
}

#[test]
fn clear_forgets_the_instances() {
    Ioc::instance(Prices { fee: 9 });
    Ioc::clear();

    assert_eq!(Ioc::get::<Prices>().fee, 5);
}

#[test]
fn a_service_can_be_built_by_hand() {
    let greeter = Greeter {
        users: Inject::from(Users),
    };

    assert_eq!(greeter.greet(2), "Hello, user 2!");
}

#[test]
fn shows_if_the_service_was_used() {
    let users = Inject::<Users>::default();

    assert_eq!(format!("{users:?}"), "Inject(not used yet)");

    users.name(1);

    assert_eq!(format!("{users:?}"), "Users");
    assert_eq!(format!("{:?}", users.clone()), "Users");
}

static SLOW_CREATED: AtomicUsize = AtomicUsize::new(0);

struct Slow;

#[service]
fn slow() -> Slow {
    SLOW_CREATED.fetch_add(1, Ordering::SeqCst);
    thread::sleep(std::time::Duration::from_millis(50));
    Slow
}

#[test]
fn two_threads_create_a_service_once() {
    let start = Arc::new(std::sync::Barrier::new(8));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let start = Arc::clone(&start);

            thread::spawn(move || {
                start.wait();
                Ioc::get::<Slow>();
            })
        })
        .collect();

    for thread in threads {
        thread.join().unwrap();
    }

    assert_eq!(SLOW_CREATED.load(Ordering::SeqCst), 1);
}

#[test]
fn a_service_is_shared_between_threads() {
    let here = Ioc::get::<Counter>().number;
    let there = thread::spawn(|| Ioc::get::<Counter>().number)
        .join()
        .unwrap();

    assert_eq!(here, there);
}

#[service]
struct Calculator;

impl Calculator {
    fn add(&self, a: u32, b: u32) -> u32 {
        a + b
    }
}

/// A facade, as `Facade.createFor()` in Node.js: functions that call the service.
struct Sum;

impl Sum {
    fn add(a: u32, b: u32) -> u32 {
        Ioc::get::<Calculator>().add(a, b)
    }
}

#[test]
fn a_facade_calls_the_service() {
    assert_eq!(Sum::add(1, 2), 3);
}

#[service]
struct Clock;

/// Without the feature `testing`, the `impl` stays as it was written.
#[service]
impl Clock {
    fn hour(&self) -> u8 {
        12
    }

    async fn later(&self, hours: u8) -> u8 {
        self.hour() + hours
    }
}

#[tokio::test]
async fn the_methods_of_a_service_run_as_written() {
    let clock = Ioc::get::<Clock>();

    assert_eq!(clock.hour(), 12);
    assert_eq!(clock.later(2).await, 14);
}

#[test]
fn reads_a_secret() {
    Env::set("APP_KEY", "base64:c2VjcmV0");
    Config::clear();

    let mailer = Ioc::get::<Mailer>();

    assert_eq!(
        mailer.key.as_ref().map(Secret::expose).unwrap(),
        "base64:c2VjcmV0"
    );
}
