//! Macros of `athenna-common`.
//!
//! Do not install this crate: `athenna-common` already brings these macros. They
//! live here only because Rust requires macros to be in a crate of their own.

mod enums;
mod exception;
mod krate;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Give an enum its list of values and the conversion from and to text.
///
/// The text is what goes to the database, to JSON and to the logs. By default it
/// is the name of the value in `snake_case`. Use `#[values(rename_all = "...")]` to
/// change all of them, with the same words that serde uses, or `#[value("...")]` to
/// change one.
///
/// The enum also needs `Clone` and `Copy`, and it stays a normal Rust enum: write
/// its methods in an `impl`. See the `Enum` trait for the methods this adds.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Enum)]
/// pub enum OrderStatus {
///     Paid,
///     WaitingPayment,
///     #[value("order.canceled")]
///     Canceled,
/// }
///
/// impl OrderStatus {
///     pub fn is_final(self) -> bool {
///         self != Self::WaitingPayment
///     }
/// }
///
/// assert_eq!(OrderStatus::WaitingPayment.to_string(), "waiting_payment");
/// assert_eq!("order.canceled".parse(), Ok(OrderStatus::Canceled));
/// assert_eq!(OrderStatus::values().len(), 3);
/// assert!(OrderStatus::Paid.is_final());
/// ```
#[proc_macro_derive(Enum, attributes(values, value))]
pub fn derive_enum(item: TokenStream) -> TokenStream {
    enums::derive(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

/// Give a status, a code and a help text to the errors of an enum or a struct.
///
/// Use it together with `Error`, which writes the message. When the error becomes an
/// `Exception`, with `?` for example, it keeps this information.
///
/// Every option is optional:
///
/// - `status`: the HTTP status. The default is 500. Outside debug mode, the HTTP server
///   answers a 500 without its message.
/// - `code`: the default is the name of the enum and of the case, such as
///   `E_BOOKING_TIME_TAKEN`.
/// - `help`: how to solve the problem. It can use the fields, as the message does.
///
/// Mark a field with `#[exception(other_infos)]` or `#[exception(details)]` to send
/// its value too.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// #[derive(Debug, Error, Exception)]
/// pub enum BookingError {
///     #[error("this time is already taken")]
///     #[exception(status = 409, help = "Choose another time.")]
///     TimeTaken,
///
///     #[error("the calendar {name} did not answer")]
///     #[exception(status = 503, code = "E_CALENDAR")]
///     Calendar {
///         name: String,
///         #[exception(other_infos)]
///         response: Value,
///     },
/// }
///
/// let exception = Exception::from(BookingError::TimeTaken);
///
/// assert_eq!(exception.status, 409);
/// assert_eq!(exception.code, "E_BOOKING_TIME_TAKEN");
/// ```
#[proc_macro_derive(Exception, attributes(exception))]
pub fn derive_exception(item: TokenStream) -> TokenStream {
    exception::derive(parse_macro_input!(item as DeriveInput))
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
