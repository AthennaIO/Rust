/// A value that the container creates, and that other services receive with
/// [`Inject<T>`](crate::Inject).
///
/// Do not implement it by hand: put `#[service]` on the struct, or on a function that
/// creates it.
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// fn uses_a_service<T: Service>() -> Inject<T> {
///     Ioc::get::<T>()
/// }
///
/// let _clock = uses_a_service::<Clock>();
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a service",
    note = "put `#[service]` on the struct, or on a function that creates it"
)]
pub trait Service: Send + Sync + Sized + 'static {
    /// One value for everybody, or a new one each time.
    #[doc(hidden)]
    const LIFETIME: Lifetime;

    /// Create the value. It never fails and never waits: an async setup goes in the
    /// `boot` of a provider.
    #[doc(hidden)]
    fn build() -> Self;
}

/// How long a service lives: `#[service]` is a singleton, and `#[service(transient)]` is
/// new each time. [`Ioc::list()`](crate::Ioc::list) shows it.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_ioc::prelude::*;
/// use athenna_ioc::Lifetime;
///
/// #[service(transient)]
/// struct Ticket;
///
/// let ticket = Ioc::list().into_iter().find(|service| service.name.ends_with("::Ticket"));
///
/// assert_eq!(ticket.map(|service| service.lifetime), Some(Lifetime::Transient));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifetime {
    /// One value for the whole application. The default.
    Singleton,
    /// A new value each time a service receives it.
    Transient,
}

/// What a field of a service can be.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "a field of a service cannot be `{Self}`",
    note = "use `Inject<T>` for a service, `Section<T>` for a section of the configuration, `#[value(\"key\")]` for one value, or a type with `Default`"
)]
pub trait Injectable {
    /// The value of the field when the service is created.
    fn injected() -> Self;
}

impl<T: Default> Injectable for T {
    fn injected() -> Self {
        T::default()
    }
}

/// A field without `#[value]`.
#[doc(hidden)]
pub fn field<T: Injectable>() -> T {
    T::injected()
}
