//! The functions of `#[routes]`, which the boot calls once.

use std::sync::Once;

use linkme::distributed_slice;

/// A function of routes that `#[routes]` registered.
#[doc(hidden)]
pub struct Routes {
    /// The path of the function, to keep one order in every start.
    pub name: &'static str,
    /// The function.
    pub register: fn(),
}

/// The functions of `#[routes]`, with the routes of HTTP.
#[doc(hidden)]
#[distributed_slice]
pub static HTTP_ROUTES: [Routes];

/// The functions of `#[routes(console)]`, with the commands of `Artisan::route()`.
#[doc(hidden)]
#[distributed_slice]
pub static CONSOLE_ROUTES: [Routes];

/// Call the functions of the routes of HTTP, only once in the process: a route written
/// twice is a mistake of the router.
pub(crate) fn register_http() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| call(&HTTP_ROUTES));
}

/// Call the functions of the commands of `Artisan::route()`, only once in the process.
pub(crate) fn register_console() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| call(&CONSOLE_ROUTES));
}

fn call(list: &[Routes]) {
    let mut found: Vec<&Routes> = list.iter().collect();

    found.sort_by_key(|routes| routes.name);

    for routes in found {
        (routes.register)();
    }
}
