//! The services that the application has, found by their names.

use std::sync::atomic::{AtomicUsize, Ordering};

use athenna_ioc::prelude::*;
use athenna_ioc::{Lifetime, Registration};

static CLOCKS: AtomicUsize = AtomicUsize::new(0);

#[service]
struct Users;

#[service(transient)]
struct Ticket;

struct Clock;

#[service]
fn clock() -> Clock {
    CLOCKS.fetch_add(1, Ordering::SeqCst);
    Clock
}

mod billing {
    use athenna_ioc::prelude::*;

    #[service(transient)]
    pub struct Invoices;
}

#[test]
fn lists_every_service_sorted_with_its_lifetime() {
    assert_eq!(
        Ioc::list(),
        [
            Registration {
                name: "list::Clock",
                lifetime: Lifetime::Singleton
            },
            Registration {
                name: "list::Ticket",
                lifetime: Lifetime::Transient
            },
            Registration {
                name: "list::Users",
                lifetime: Lifetime::Singleton
            },
            Registration {
                name: "list::billing::Invoices",
                lifetime: Lifetime::Transient
            },
        ]
    );
}

#[test]
fn finds_a_service_by_its_path_or_its_name() {
    assert!(Ioc::has("list::Users"));
    assert!(Ioc::has("Users"));
    assert!(Ioc::has("list::billing::Invoices"));
    assert!(Ioc::has("Invoices"));
}

#[test]
fn finds_a_service_created_by_a_function_by_the_name_of_its_type() {
    assert!(Ioc::has("Clock"));
    assert!(!Ioc::has("clock"));
}

#[test]
fn a_service_that_does_not_exist_is_not_found() {
    assert!(!Ioc::has("Payments"));
    assert!(!Ioc::has("billing::Invoices"));
    assert!(!Ioc::has(""));
}

#[test]
fn listing_creates_no_service() {
    let _ = Ioc::list();
    let _ = Ioc::has("Clock");

    assert_eq!(CLOCKS.load(Ordering::SeqCst), 0);

    let _ = Ioc::get::<Clock>();

    assert_eq!(CLOCKS.load(Ordering::SeqCst), 1);
}
