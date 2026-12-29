use std::any::{Any, TypeId, type_name};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use linkme::distributed_slice;

use crate::error::{Problem, Problems};
use crate::service::Lifetime;
use crate::{Inject, IocError, Service};

/// The problems that the checks of the services find.
#[doc(hidden)]
pub type Found = Vec<Problem>;

/// A struct or a function with `#[service]`.
#[doc(hidden)]
pub struct ServiceEntry {
    /// The name of the struct, for the messages of the check.
    pub name: &'static str,
    /// The path of the type, such as `app::services::Users`.
    pub path: fn() -> &'static str,
    /// One value for everybody, or a new one each time.
    pub lifetime: Lifetime,
    /// Find the `#[value]` that the configuration cannot fill.
    pub check: fn(&mut Found),
}

/// Every service, from every crate that is linked.
#[doc(hidden)]
#[distributed_slice]
pub static SERVICES: [ServiceEntry];

/// A service of the application, as [`Ioc::list()`] gives it.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_ioc::prelude::*;
/// use athenna_ioc::{Lifetime, Registration};
///
/// #[service]
/// struct Users;
///
/// let users: Vec<Registration> = Ioc::list()
///     .into_iter()
///     .filter(|service| service.name.ends_with("::Users"))
///     .collect();
///
/// assert_eq!(users.len(), 1);
/// assert_eq!(users[0].lifetime, Lifetime::Singleton);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Registration {
    /// The path of its type, such as `app::services::Users`.
    pub name: &'static str,
    /// One value for everybody, or a new one each time.
    pub lifetime: Lifetime,
}

/// One cell per service, so each one is created once even when two threads ask for it.
type Cell = Arc<dyn Any + Send + Sync>;

static SINGLETONS: RwLock<BTreeMap<TypeId, Cell>> = RwLock::new(BTreeMap::new());

thread_local! {
    /// The services being created in this thread, to stop a service that needs itself.
    static BUILDING: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// The service container: it creates the services and gives the same value to everybody.
///
/// A service is a struct with `#[service]`. Inside other services, receive it with
/// [`Inject<T>`]; anywhere else, with [`Ioc::get()`].
pub struct Ioc;

impl Ioc {
    /// Get a service.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// impl Users {
    ///     fn count(&self) -> usize {
    ///         3
    ///     }
    /// }
    ///
    /// assert_eq!(Ioc::get::<Users>().count(), 3);
    /// ```
    ///
    /// A type without `#[service]` does not compile:
    ///
    /// ```compile_fail,E0277
    /// use athenna_ioc::prelude::*;
    ///
    /// struct Users;
    ///
    /// Ioc::get::<Users>();
    /// ```
    pub fn get<T: Service>() -> Inject<T> {
        Inject::resolved(resolve::<T>())
    }

    /// Use this value as the service, from now on. A test uses it to put a fake in place.
    ///
    /// Who already received the service keeps the old value, so call it before the code
    /// that uses the service.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Prices {
    ///     #[value("app.prices.fee", default = 5)]
    ///     fee: u32,
    /// }
    ///
    /// Ioc::instance(Prices { fee: 9 });
    ///
    /// assert_eq!(Ioc::get::<Prices>().fee, 9);
    /// ```
    pub fn instance<T: Service>(value: T) -> Inject<T> {
        let value = Arc::new(value);
        let cell: Arc<OnceLock<Arc<T>>> = Arc::new(OnceLock::from(Arc::clone(&value)));

        SINGLETONS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(TypeId::of::<T>(), cell);

        Inject::resolved(value)
    }

    /// Forget every service and every [`Ioc::instance()`]. The next use creates them
    /// again. Tests use it to start from zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Prices {
    ///     #[value("app.prices.fee", default = 5)]
    ///     fee: u32,
    /// }
    ///
    /// Ioc::instance(Prices { fee: 9 });
    /// Ioc::clear();
    ///
    /// assert_eq!(Ioc::get::<Prices>().fee, 5);
    /// ```
    pub fn clear() {
        SINGLETONS
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Every service of the application, sorted by the path of its type.
    ///
    /// It has the services that are in the binary. A crate that the binary never uses is
    /// left out by Rust, with its services. The path comes from
    /// [`std::any::type_name`], whose text Rust may change between versions: show it, but
    /// do not save it.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// assert!(Ioc::list().iter().any(|service| service.name.ends_with("::Users")));
    /// ```
    pub fn list() -> Vec<Registration> {
        let mut found: Vec<_> = SERVICES
            .iter()
            .map(|entry| Registration {
                name: (entry.path)(),
                lifetime: entry.lifetime,
            })
            .collect();

        found.sort_by_key(|service| service.name);
        found
    }

    /// Check if the application has a service, by the path of its type, such as
    /// `app::services::Users`, or by its name, `Users`.
    ///
    /// A name alone finds a `Users` of any module. In code, a service that does not exist
    /// does not compile, so it is for code that only knows the name, such as a command that
    /// shows what the application has. Like [`Ioc::list()`], it only knows the services
    /// that are in the binary.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// assert!(Ioc::has("Users"));
    /// assert!(!Ioc::has("Invoices"));
    /// ```
    pub fn has(name: &str) -> bool {
        SERVICES.iter().any(|entry| {
            let path = (entry.path)();

            path == name || entry.name == name
        })
    }

    /// Check every `#[value]` of every service, and list all the problems at once.
    ///
    /// The boot calls it after the configuration is loaded, so a wrong key stops the
    /// application before the first request.
    ///
    /// # Errors
    ///
    /// [`IocError::Invalid`] when a key does not exist, or when its value has another type.
    /// The list has the names of the services and of the keys, never the values.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_ioc::prelude::*;
    ///
    /// Ioc::check()?;
    /// # Ok::<(), IocError>(())
    /// ```
    pub fn check() -> Result<(), IocError> {
        let mut found = Found::new();

        for registration in SERVICES {
            (registration.check)(&mut found);
        }

        if found.is_empty() {
            Ok(())
        } else {
            Err(IocError::Invalid(Problems::from(found)))
        }
    }
}

/// Find or create a service.
pub(crate) fn resolve<T: Service>() -> Arc<T> {
    let id = TypeId::of::<T>();
    let cell = {
        let singletons = SINGLETONS.read().unwrap_or_else(PoisonError::into_inner);

        singletons.get(&id).cloned()
    };

    // An instance replaces the service, whatever its lifetime.
    if let Some(value) = cell
        .as_ref()
        .and_then(|cell| cell_of::<T>(cell)?.get().cloned())
    {
        return value;
    }

    match T::LIFETIME {
        Lifetime::Transient => Arc::new(build::<T>()),
        Lifetime::Singleton => {
            let cell = match cell {
                Some(cell) => cell,
                None => {
                    let mut singletons = SINGLETONS.write().unwrap_or_else(PoisonError::into_inner);
                    let created: Cell = Arc::new(OnceLock::<Arc<T>>::new());

                    Arc::clone(singletons.entry(id).or_insert(created))
                }
            };

            match cell_of::<T>(&cell) {
                Some(cell) => {
                    if let Some(value) = cell.get() {
                        return Arc::clone(value);
                    }

                    // Not inside `get_or_init()` alone: a service that needs itself would wait
                    // for itself forever. `build()` stops it first, with a message.
                    stop_if_building::<T>();
                    Arc::clone(cell.get_or_init(|| Arc::new(build::<T>())))
                }
                None => Arc::new(build::<T>()),
            }
        }
    }
}

fn cell_of<T: Service>(cell: &Cell) -> Option<&OnceLock<Arc<T>>> {
    cell.downcast_ref::<OnceLock<Arc<T>>>()
}

/// Create a service, and remember that it is being created while its code runs.
fn build<T: Service>() -> T {
    /// Forget the service when its creation ends, even if its code panics.
    struct Built;

    impl Drop for Built {
        fn drop(&mut self) {
            BUILDING.with(|building| building.borrow_mut().pop());
        }
    }

    stop_if_building::<T>();
    BUILDING.with(|building| building.borrow_mut().push(type_name::<T>()));

    let _built = Built;

    T::build()
}

/// A service whose creation needs itself never ends. Rust would overflow the stack and
/// stop with no explanation, so it stops here with the chain of services instead.
fn stop_if_building<T: Service>() {
    let name = type_name::<T>();
    let chain = BUILDING.with(|building| {
        let building = building.borrow();

        building
            .contains(&name)
            .then(|| building.iter().copied().chain([name]).collect::<Vec<_>>())
    });

    if let Some(chain) = chain {
        eprintln!(
            "error: the service `{name}` needs itself to be created: {}. Receive it with \
             `Inject<T>`, which waits for the first use, instead of `Ioc::get()` inside the \
             function with `#[service]`.",
            chain.join(" -> ")
        );
        std::process::abort();
    }
}
