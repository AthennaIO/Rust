use std::fmt::{self, Debug, Formatter};
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use crate::Service;
use crate::container::resolve;

/// A service that another one receives.
///
/// It is found the first time it is used, so two services may receive each other. A
/// service that does not exist does not compile.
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
///         2
///     }
/// }
///
/// #[service]
/// struct Report {
///     users: Inject<Users>,
/// }
///
/// assert_eq!(Ioc::get::<Report>().users.count(), 2);
/// ```
pub struct Inject<T: Service> {
    value: OnceLock<Arc<T>>,
}

impl<T: Service> Inject<T> {
    pub(crate) fn resolved(value: Arc<T>) -> Self {
        Self {
            value: OnceLock::from(value),
        }
    }
}

/// Empty until the first use. A field `Inject<T>` of a service starts like this.
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// let clock = Inject::<Clock>::default();
///
/// let _same: &Clock = &clock;
/// ```
impl<T: Service> Default for Inject<T> {
    fn default() -> Self {
        Self {
            value: OnceLock::new(),
        }
    }
}

impl<T: Service> Deref for Inject<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value.get_or_init(resolve::<T>)
    }
}

impl<T: Service> AsRef<T> for Inject<T> {
    fn as_ref(&self) -> &T {
        self
    }
}

/// A value created by hand, as a test does to build a service without the container.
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
/// let prices = Inject::from(Prices { fee: 9 });
///
/// assert_eq!(prices.fee, 9);
/// ```
impl<T: Service> From<T> for Inject<T> {
    fn from(value: T) -> Self {
        Self::resolved(Arc::new(value))
    }
}

impl<T: Service> Clone for Inject<T> {
    fn clone(&self) -> Self {
        match self.value.get() {
            Some(value) => Self::resolved(Arc::clone(value)),
            None => Self::default(),
        }
    }
}

impl<T: Service + Debug> Debug for Inject<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self.value.get() {
            Some(value) => value.fmt(formatter),
            None => formatter.write_str("Inject(not used yet)"),
        }
    }
}
