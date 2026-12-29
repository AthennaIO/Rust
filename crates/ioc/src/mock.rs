//! Replace the methods of a service in a test.
//!
//! Put `#[service]` on the `impl` of the service. With the feature `testing`, which
//! `athenna-test` turns on in the tests of a project, each method checks first if a test
//! replaced it:
//!
//! ```toml
//! [dev-dependencies]
//! athenna = { version = "0.1", features = ["test"] }
//! ```
//!
//! A normal build has no trace of it.
//!
//! # Examples
//!
//! ```
//! use athenna_ioc::prelude::*;
//!
//! #[service]
//! struct Users;
//!
//! #[service]
//! impl Users {
//!     fn name(&self, id: u32) -> String {
//!         format!("user {id}")
//!     }
//! }
//!
//! let name = Users::mock().name().returns("Ana".to_string());
//!
//! assert_eq!(Ioc::get::<Users>().name(7), "Ana");
//! name.assert_called_once_with(7);
//! assert_eq!(name.first().arg::<u32>(0), 7);
//! ```

// An assert fails the test the way `assert!` does: with a panic. These functions only
// exist with the feature `testing`, which only the tests turn on.
#![allow(clippy::panic)]

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

/// Turned on by the first mock, so a test without mocks does no lookup.
static ACTIVE: AtomicBool = AtomicBool::new(false);

static MOCKS: RwLock<BTreeMap<TypeId, Arc<dyn Any + Send + Sync>>> = RwLock::new(BTreeMap::new());

/// The order of every call of every mock, for `assert_called_before()`.
static ORDER: AtomicU64 = AtomicU64::new(0);

/// A value kept from a call, or an answer that receives the arguments.
type Kept = Arc<dyn Any + Send + Sync>;

enum Answer<R> {
    /// An answer that does not look at the arguments.
    Value(Arc<dyn Fn() -> R + Send + Sync>),
    /// A `Box<dyn Fn(arguments) -> R>`, which the method itself knows how to call.
    WithArguments(Kept),
    /// The code of the method itself, as `spy()` asks.
    Itself,
}

impl<R> Clone for Answer<R> {
    fn clone(&self) -> Self {
        match self {
            Self::Value(answer) => Self::Value(Arc::clone(answer)),
            Self::WithArguments(answer) => Self::WithArguments(Arc::clone(answer)),
            Self::Itself => Self::Itself,
        }
    }
}

/// Which calls an answer is for.
#[derive(Clone)]
enum Selector {
    Every,
    /// The number of the call, the first one being 1.
    Call(usize),
    Arguments(Arc<Vec<Arg>>),
    /// The number of the call among the ones with these arguments.
    ArgumentsCall(Arc<Vec<Arg>>, usize),
}

struct Rules<R> {
    /// `None` when the method keeps its own code.
    every: Option<Answer<R>>,
    calls: BTreeMap<usize, Answer<R>>,
    arguments: Vec<(Arc<Vec<Arg>>, Answer<R>)>,
    argument_calls: Vec<(Arc<Vec<Arg>>, usize, Answer<R>)>,
}

struct Entry<R> {
    label: &'static str,
    rules: Mutex<Rules<R>>,
    calls: Arc<Mutex<Vec<Call>>>,
}

/// A method that a test is about to replace. `Type::mock().method()` returns it.
///
/// It may be kept to give an answer for each call:
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// #[service]
/// impl Clock {
///     fn hour(&self) -> u8 {
///         12
///     }
/// }
///
/// let hour = Clock::mock().hour();
///
/// hour.on_first_call().returns(9);
/// hour.returns(10);
///
/// let clock = Ioc::get::<Clock>();
///
/// assert_eq!(clock.hour(), 9);
/// assert_eq!(clock.hour(), 10);
/// ```
pub struct When<R, C = Calls> {
    id: TypeId,
    entry: Arc<Entry<R>>,
    selector: Selector,
    kind: PhantomData<fn() -> C>,
}

impl<R, C> Clone for When<R, C> {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            entry: Arc::clone(&self.entry),
            selector: self.selector.clone(),
            kind: PhantomData,
        }
    }
}

impl<R: 'static, C: From<Calls>> When<R, C> {
    /// Answer with this value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// Clock::mock().hour().returns(9);
    ///
    /// assert_eq!(Ioc::get::<Clock>().hour(), 9);
    /// ```
    pub fn returns(&self, value: R) -> C
    where
        R: Clone + Send + Sync,
    {
        self.answer(Answer::Value(Arc::new(move || value.clone())))
    }

    /// Keep the method as it is, and only watch its calls.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().spy();
    ///
    /// assert_eq!(Ioc::get::<Clock>().hour(), 12);
    /// hour.assert_called_once();
    /// ```
    pub fn spy(&self) -> C {
        self.answer(Answer::Itself)
    }

    /// The calls of the method, without changing its answer.
    #[doc(hidden)]
    pub fn __calls(&self) -> C {
        C::from(Calls {
            id: self.id,
            entry: Arc::clone(&self.entry) as Arc<dyn Any + Send + Sync>,
            calls: Arc::clone(&self.entry.calls),
            label: self.entry.label,
        })
    }

    /// Answer with a function that takes no argument.
    #[doc(hidden)]
    pub fn __returns_with(&self, answer: impl Fn() -> R + Send + Sync + 'static) -> C {
        self.answer(Answer::Value(Arc::new(answer)))
    }

    /// Answer with a `Box<dyn Fn(arguments) -> R>` that the method calls.
    #[doc(hidden)]
    pub fn __returns_with_arguments(&self, answer: Kept) -> C {
        self.answer(Answer::WithArguments(answer))
    }

    /// The same method, for one call only. The first call is 1.
    ///
    /// # Panics
    ///
    /// When the number is 0.
    #[doc(hidden)]
    #[must_use]
    pub fn __on_call(&self, number: usize) -> Self {
        if number == 0 {
            panic!("the calls are counted from 1: `on_call(1)` is the first one");
        }

        let selector = match &self.selector {
            Selector::Arguments(arguments) | Selector::ArgumentsCall(arguments, _) => {
                Selector::ArgumentsCall(Arc::clone(arguments), number)
            }
            Selector::Every | Selector::Call(_) => Selector::Call(number),
        };

        Self {
            selector,
            ..self.clone()
        }
    }

    /// The same method, for the calls with these arguments.
    #[doc(hidden)]
    #[must_use]
    pub fn __with_args(&self, arguments: Vec<Arg>) -> Self {
        let arguments = Arc::new(arguments);
        let selector = match &self.selector {
            Selector::Call(number) | Selector::ArgumentsCall(_, number) => {
                Selector::ArgumentsCall(arguments, *number)
            }
            Selector::Every | Selector::Arguments(_) => Selector::Arguments(arguments),
        };

        Self {
            selector,
            ..self.clone()
        }
    }

    fn answer(&self, answer: Answer<R>) -> C {
        {
            let mut rules = self
                .entry
                .rules
                .lock()
                .unwrap_or_else(PoisonError::into_inner);

            match &self.selector {
                Selector::Every => {
                    rules.every = match answer {
                        Answer::Itself => None,
                        answer => Some(answer),
                    };
                }
                Selector::Call(number) => {
                    rules.calls.insert(*number, answer);
                }
                Selector::Arguments(arguments) => {
                    rules.arguments.push((Arc::clone(arguments), answer));
                }
                Selector::ArgumentsCall(arguments, number) => {
                    rules
                        .argument_calls
                        .push((Arc::clone(arguments), *number, answer));
                }
            }
        }

        self.__calls()
    }
}

impl<T: 'static, E: 'static, C: From<Calls>> When<Result<T, E>, C> {
    /// Answer with `Ok(value)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// #[service]
    /// impl Users {
    ///     async fn name(&self, id: u32) -> Result<String> {
    ///         Ok(format!("user {id}"))
    ///     }
    /// }
    ///
    /// Users::mock().name().resolve("Ana".to_string());
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// assert_eq!(Ioc::get::<Users>().name(7).await?, "Ana");
    /// # Ok::<(), Exception>(())
    /// # })?;
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn resolve(&self, value: T) -> C
    where
        T: Clone + Send + Sync,
    {
        self.answer(Answer::Value(Arc::new(move || Ok(value.clone()))))
    }

    /// Answer with `Err(error)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// #[service]
    /// impl Users {
    ///     fn name(&self, id: u32) -> Result<String> {
    ///         Ok(format!("user {id}"))
    ///     }
    /// }
    ///
    /// Users::mock().name().reject(Exception::new("the API is down"));
    ///
    /// let error = Ioc::get::<Users>().name(7).unwrap_err();
    ///
    /// assert_eq!(error.message, "the API is down");
    /// ```
    pub fn reject(&self, error: E) -> C
    where
        E: Clone + Send + Sync,
    {
        self.answer(Answer::Value(Arc::new(move || Err(error.clone()))))
    }
}

/// What `resolve()` needs: a method that returns `Result<T, E>`.
#[doc(hidden)]
pub trait Resolve<T, C> {
    /// Answer with `Ok(value)`.
    fn resolve(&self, value: T) -> C;
}

impl<T: Clone + Send + Sync + 'static, E: 'static, C: From<Calls>> Resolve<T, C>
    for When<Result<T, E>, C>
{
    fn resolve(&self, value: T) -> C {
        When::resolve(self, value)
    }
}

/// What `reject()` needs: a method that returns `Result<T, E>`.
#[doc(hidden)]
pub trait Reject<E, C> {
    /// Answer with `Err(error)`.
    fn reject(&self, error: E) -> C;
}

impl<T: 'static, E: Clone + Send + Sync + 'static, C: From<Calls>> Reject<E, C>
    for When<Result<T, E>, C>
{
    fn reject(&self, error: E) -> C {
        When::reject(self, error)
    }
}

/// The calls of a replaced method, to check them at the end of a test.
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// #[service]
/// impl Clock {
///     fn hour(&self) -> u8 {
///         12
///     }
/// }
///
/// let hour = Clock::mock().hour().returns(9);
///
/// hour.assert_not_called();
/// ```
#[derive(Clone)]
pub struct Calls {
    id: TypeId,
    entry: Arc<dyn Any + Send + Sync>,
    calls: Arc<Mutex<Vec<Call>>>,
    label: &'static str,
}

impl Calls {
    /// How many times the method was called.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    /// let clock = Ioc::get::<Clock>();
    ///
    /// clock.hour();
    /// clock.hour();
    ///
    /// assert_eq!(hour.count(), 2);
    /// ```
    pub fn count(&self) -> usize {
        self.lock().len()
    }

    /// Each call, the first one first.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Users;
    ///
    /// #[service]
    /// impl Users {
    ///     fn name(&self, id: u32, active: bool) -> String {
    ///         format!("user {id}")
    ///     }
    /// }
    ///
    /// let name = Users::mock().name().returns("Ana".to_string());
    ///
    /// Ioc::get::<Users>().name(7, true);
    ///
    /// assert_eq!(name.list()[0].args(), [Some("7".to_string()), Some("true".to_string())]);
    /// ```
    pub fn list(&self) -> Vec<Call> {
        self.lock().clone()
    }

    /// The first call.
    ///
    /// # Panics
    ///
    /// When the method was never called, which fails the test.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Mailer;
    ///
    /// #[service]
    /// impl Mailer {
    ///     fn send(&self, to: &str) {}
    /// }
    ///
    /// let send = Mailer::mock().send().returns(());
    ///
    /// Ioc::get::<Mailer>().send("ana@example.com");
    ///
    /// assert_eq!(send.first().arg::<String>(0), "ana@example.com");
    /// ```
    #[track_caller]
    pub fn first(&self) -> Call {
        match self.lock().first() {
            Some(call) => call.clone(),
            None => panic!("`{}` was never called", self.label),
        }
    }

    /// The last call.
    ///
    /// # Panics
    ///
    /// When the method was never called, which fails the test.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Mailer;
    ///
    /// #[service]
    /// impl Mailer {
    ///     fn send(&self, to: &str) {}
    /// }
    ///
    /// let send = Mailer::mock().send().returns(());
    /// let mailer = Ioc::get::<Mailer>();
    ///
    /// mailer.send("ana@example.com");
    /// mailer.send("lima@example.com");
    ///
    /// assert_eq!(send.last().arg::<String>(0), "lima@example.com");
    /// ```
    #[track_caller]
    pub fn last(&self) -> Call {
        match self.lock().last() {
            Some(call) => call.clone(),
            None => panic!("`{}` was never called", self.label),
        }
    }

    /// Fail the test unless the method was called.
    ///
    /// # Panics
    ///
    /// When the method was never called.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    ///
    /// Ioc::get::<Clock>().hour();
    ///
    /// hour.assert_called();
    /// ```
    #[track_caller]
    pub fn assert_called(&self) {
        if self.count() == 0 {
            panic!("`{}` was never called", self.label);
        }
    }

    /// Fail the test unless the method was called once.
    ///
    /// # Panics
    ///
    /// When the method was not called exactly once.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    ///
    /// Ioc::get::<Clock>().hour();
    ///
    /// hour.assert_called_once();
    /// ```
    #[track_caller]
    pub fn assert_called_once(&self) {
        self.assert_called_times(1);
    }

    /// Fail the test unless the method was called this many times.
    ///
    /// # Panics
    ///
    /// When the method was called another number of times.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    /// let clock = Ioc::get::<Clock>();
    ///
    /// clock.hour();
    /// clock.hour();
    ///
    /// hour.assert_called_times(2);
    /// ```
    #[track_caller]
    pub fn assert_called_times(&self, times: usize) {
        let count = self.count();

        if count != times {
            panic!(
                "`{}` was called {}, and not {}\n{}",
                self.label,
                times_text(count),
                times_text(times),
                self.describe()
            );
        }
    }

    /// Fail the test if the method was called.
    ///
    /// # Panics
    ///
    /// When the method was called.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    ///
    /// hour.assert_not_called();
    /// ```
    #[track_caller]
    pub fn assert_not_called(&self) {
        self.assert_called_times(0);
    }

    /// Fail the test unless the first call of this method came before the last call of
    /// the other.
    ///
    /// # Panics
    ///
    /// When this method was not called, or was called only after the other.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Orders;
    ///
    /// #[service]
    /// impl Orders {
    ///     fn pay(&self) {}
    ///
    ///     fn ship(&self) {}
    /// }
    ///
    /// let pay = Orders::mock().pay().returns(());
    /// let ship = Orders::mock().ship().returns(());
    /// let orders = Ioc::get::<Orders>();
    ///
    /// orders.pay();
    /// orders.ship();
    ///
    /// pay.assert_called_before(&ship);
    /// ship.assert_called_after(&pay);
    /// ```
    #[track_caller]
    pub fn assert_called_before(&self, other: &Calls) {
        if !self.called_before(other) {
            panic!("`{}` was not called before `{}`", self.label, other.label);
        }
    }

    /// Fail the test if the first call of this method came before the last call of the
    /// other.
    ///
    /// # Panics
    ///
    /// When this method was called before the other.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Orders;
    ///
    /// #[service]
    /// impl Orders {
    ///     fn pay(&self) {}
    ///
    ///     fn ship(&self) {}
    /// }
    ///
    /// let pay = Orders::mock().pay().returns(());
    /// let ship = Orders::mock().ship().returns(());
    /// let orders = Ioc::get::<Orders>();
    ///
    /// orders.ship();
    /// orders.pay();
    ///
    /// pay.assert_not_called_before(&ship);
    /// ship.assert_not_called_after(&pay);
    /// ```
    #[track_caller]
    pub fn assert_not_called_before(&self, other: &Calls) {
        if self.called_before(other) {
            panic!("`{}` was called before `{}`", self.label, other.label);
        }
    }

    /// Fail the test unless the last call of this method came after the first call of
    /// the other.
    ///
    /// # Panics
    ///
    /// When one of the methods was not called, or this one was called only before.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Orders;
    ///
    /// #[service]
    /// impl Orders {
    ///     fn pay(&self) {}
    ///
    ///     fn ship(&self) {}
    /// }
    ///
    /// let pay = Orders::mock().pay().returns(());
    /// let ship = Orders::mock().ship().returns(());
    /// let orders = Ioc::get::<Orders>();
    ///
    /// orders.pay();
    /// orders.ship();
    ///
    /// ship.assert_called_after(&pay);
    /// ```
    #[track_caller]
    pub fn assert_called_after(&self, other: &Calls) {
        if !self.called_after(other) {
            panic!("`{}` was not called after `{}`", self.label, other.label);
        }
    }

    /// Fail the test if the last call of this method came after the first call of the
    /// other.
    ///
    /// # Panics
    ///
    /// When this method was called after the other.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Orders;
    ///
    /// #[service]
    /// impl Orders {
    ///     fn pay(&self) {}
    ///
    ///     fn ship(&self) {}
    /// }
    ///
    /// let pay = Orders::mock().pay().returns(());
    /// let ship = Orders::mock().ship().returns(());
    /// let orders = Ioc::get::<Orders>();
    ///
    /// orders.pay();
    /// orders.ship();
    ///
    /// pay.assert_not_called_after(&ship);
    /// ```
    #[track_caller]
    pub fn assert_not_called_after(&self, other: &Calls) {
        if self.called_after(other) {
            panic!("`{}` was called after `{}`", self.label, other.label);
        }
    }

    /// Forget the calls so far. The answers stay.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    ///
    /// Ioc::get::<Clock>().hour();
    /// hour.reset_history();
    ///
    /// hour.assert_not_called();
    /// assert_eq!(Ioc::get::<Clock>().hour(), 9);
    /// ```
    pub fn reset_history(&self) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Put the method back as it was.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Clock;
    ///
    /// #[service]
    /// impl Clock {
    ///     fn hour(&self) -> u8 {
    ///         12
    ///     }
    /// }
    ///
    /// let hour = Clock::mock().hour().returns(9);
    ///
    /// hour.restore();
    ///
    /// assert_eq!(Ioc::get::<Clock>().hour(), 12);
    /// ```
    pub fn restore(&self) {
        let mut mocks = MOCKS.write().unwrap_or_else(PoisonError::into_inner);

        // A newer mock of the same method stays.
        if mocks
            .get(&self.id)
            .is_some_and(|entry| Arc::ptr_eq(entry, &self.entry))
        {
            mocks.remove(&self.id);
        }
    }

    /// Fail unless a call had these arguments.
    #[doc(hidden)]
    #[track_caller]
    pub fn __assert_called_with(&self, arguments: Vec<Arg>) {
        if !self.lock().iter().any(|call| call.matches(&arguments)) {
            panic!(
                "`{}` was never called with {}\n{}",
                self.label,
                describe(&arguments),
                self.describe()
            );
        }
    }

    /// Fail unless the method was called once, with these arguments.
    #[doc(hidden)]
    #[track_caller]
    pub fn __assert_called_once_with(&self, arguments: Vec<Arg>) {
        self.__assert_called_times_with(1, arguments);
    }

    /// Fail unless the method was called this many times, and a call had these
    /// arguments.
    #[doc(hidden)]
    #[track_caller]
    pub fn __assert_called_times_with(&self, times: usize, arguments: Vec<Arg>) {
        self.assert_called_times(times);
        self.__assert_called_with(arguments);
    }

    /// Fail if a call had these arguments.
    #[doc(hidden)]
    #[track_caller]
    pub fn __assert_not_called_with(&self, arguments: Vec<Arg>) {
        if self.lock().iter().any(|call| call.matches(&arguments)) {
            panic!(
                "`{}` was called with {}\n{}",
                self.label,
                describe(&arguments),
                self.describe()
            );
        }
    }

    // One lock at a time: two handles of the same method share their calls.
    fn called_before(&self, other: &Calls) -> bool {
        let first = self.lock().first().map(|call| call.order);
        let last = other.lock().last().map(|call| call.order);

        match (first, last) {
            (Some(first), Some(last)) => first < last,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    fn called_after(&self, other: &Calls) -> bool {
        let last = self.lock().last().map(|call| call.order);
        let first = other.lock().first().map(|call| call.order);

        match (last, first) {
            (Some(last), Some(first)) => last > first,
            _ => false,
        }
    }

    /// The calls, to show in a failed assert.
    fn describe(&self) -> String {
        let calls = self.lock();

        if calls.is_empty() {
            return "It was never called.".to_string();
        }

        calls
            .iter()
            .enumerate()
            .map(|(index, call)| format!("  call {}: {}", index + 1, call.describe()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Call>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Debug for Calls {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Calls")
            .field("method", &self.label)
            .field("list", &self.list())
            .finish()
    }
}

fn times_text(times: usize) -> String {
    match times {
        0 => "0 times".to_string(),
        1 => "once".to_string(),
        times => format!("{times} times"),
    }
}

fn describe(arguments: &[Arg]) -> String {
    let texts: Vec<String> = arguments.iter().map(Arg::describe).collect();

    format!("({})", texts.join(", "))
}

/// One call of a replaced method.
///
/// # Examples
///
/// ```
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Mailer;
///
/// #[service]
/// impl Mailer {
///     fn send(&self, to: &str) {}
/// }
///
/// let send = Mailer::mock().send().returns(());
///
/// Ioc::get::<Mailer>().send("ana@example.com");
///
/// let call = send.first();
///
/// assert_eq!(call.arg::<String>(0), "ana@example.com");
/// ```
#[derive(Clone)]
pub struct Call {
    order: u64,
    values: Vec<Option<Kept>>,
    texts: Vec<Option<String>>,
    returned: Returned,
}

impl Call {
    /// The arguments, as `{:?}` writes them. `None` for a type without `Debug`.
    ///
    /// A [`Secret`](athenna_common::Secret) is always `***`, so two different secrets
    /// look the same here.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Mailer;
    ///
    /// #[service]
    /// impl Mailer {
    ///     fn send(&self, to: &str) {}
    /// }
    ///
    /// let send = Mailer::mock().send().returns(());
    ///
    /// Ioc::get::<Mailer>().send("ana@example.com");
    ///
    /// assert_eq!(send.list()[0].args(), [Some("\"ana@example.com\"".to_string())]);
    /// ```
    pub fn args(&self) -> &[Option<String>] {
        &self.texts
    }

    /// A copy of an argument, the first one being 0.
    ///
    /// An argument written `&str` is kept as a `String`, and `&User` as a `User`. The
    /// type needs `Clone`.
    ///
    /// # Panics
    ///
    /// When there is no such argument, when its type is another one, or when it was not
    /// kept because its type has no `Clone`. Each one fails the test.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[derive(Debug, Clone)]
    /// struct Order {
    ///     total: u32,
    /// }
    ///
    /// #[service]
    /// struct Payments;
    ///
    /// #[service]
    /// impl Payments {
    ///     fn charge(&self, order: &Order, note: &str) {}
    /// }
    ///
    /// let charge = Payments::mock().charge().returns(());
    ///
    /// Ioc::get::<Payments>().charge(&Order { total: 50 }, "first");
    ///
    /// let order = charge.first().arg::<Order>(0);
    ///
    /// assert_eq!(order.total, 50);
    /// assert_eq!(charge.first().arg::<String>(1), "first");
    /// ```
    #[track_caller]
    pub fn arg<T: Clone + 'static>(&self, index: usize) -> T {
        match self.values.get(index) {
            Some(Some(value)) => match value.downcast_ref::<T>() {
                Some(value) => value.clone(),
                None => panic!(
                    "the argument {index} is not a `{}`",
                    std::any::type_name::<T>()
                ),
            },
            Some(None) => panic!(
                "the argument {index} was not kept: its type has no `Clone`, or the mock \
                 keeps only its text. Read it with `args()`"
            ),
            None => panic!(
                "there is no argument {index}: there are {}",
                self.values.len()
            ),
        }
    }

    /// A copy of what the call returned: the answer of the test, or what the method itself
    /// returned.
    ///
    /// The type needs `Clone`. Only the value is kept, never its text, so a token that a
    /// method returns never reaches the output of a failed assert.
    ///
    /// # Panics
    ///
    /// When the call did not return, as when it panicked or its future was dropped, when
    /// the type has no `Clone`, or when it is another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Prices;
    ///
    /// #[service]
    /// impl Prices {
    ///     fn of(&self, product: u32) -> u32 {
    ///         product * 10
    ///     }
    /// }
    ///
    /// let of = Prices::mock().of().spy();
    ///
    /// Ioc::get::<Prices>().of(7);
    ///
    /// assert_eq!(of.first().return_value::<u32>(), 70);
    /// ```
    #[track_caller]
    pub fn return_value<T: Clone + 'static>(&self) -> T {
        match self.returned.0.get() {
            Some(Some(value)) => match value.downcast_ref::<T>() {
                Some(value) => value.clone(),
                None => panic!("the call did not return a `{}`", std::any::type_name::<T>()),
            },
            Some(None) => {
                panic!("what the call returned was not kept: its type has no `Clone`")
            }
            None => panic!(
                "the call did not return: it panicked, or its future was dropped before the end"
            ),
        }
    }

    fn matches(&self, arguments: &[Arg]) -> bool {
        self.texts.len() == arguments.len()
            && self
                .texts
                .iter()
                .zip(arguments)
                .all(|(text, argument)| argument.matches(text.as_deref()))
    }

    fn describe(&self) -> String {
        let texts: Vec<&str> = self
            .texts
            .iter()
            .map(|text| text.as_deref().unwrap_or("<no Debug>"))
            .collect();

        format!("({})", texts.join(", "))
    }
}

impl Debug for Call {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Call")
            .field("args", &self.texts)
            .finish()
    }
}

impl PartialEq for Call {
    fn eq(&self, other: &Self) -> bool {
        self.texts == other.texts
    }
}

/// An argument that an assert expects: a value, compared by how `{:?}` writes it, or
/// [`Match::any()`].
///
/// # Examples
///
/// ```
/// use athenna_ioc::mock::IntoArg;
///
/// let _argument = "ana@example.com".into_arg();
/// ```
#[derive(Debug, Clone)]
pub struct Arg(Expected);

#[derive(Debug, Clone)]
enum Expected {
    Any,
    Text(String),
}

impl Arg {
    fn matches(&self, text: Option<&str>) -> bool {
        match &self.0 {
            Expected::Any => true,
            Expected::Text(expected) => text == Some(expected.as_str()),
        }
    }

    fn describe(&self) -> String {
        match &self.0 {
            Expected::Any => "any".to_string(),
            Expected::Text(text) => text.clone(),
        }
    }
}

/// What an assert of the calls accepts as an argument: any value with `Debug`, or
/// [`Match::any()`].
///
/// # Examples
///
/// ```
/// use athenna_ioc::mock::{IntoArg, Match};
///
/// let _ = 7.into_arg();
/// let _ = Match::any().into_arg();
/// ```
pub trait IntoArg {
    /// The argument that the assert expects.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::mock::IntoArg;
    ///
    /// let _ = "Ana".into_arg();
    /// ```
    fn into_arg(self) -> Arg;
}

impl<T: Debug> IntoArg for T {
    fn into_arg(self) -> Arg {
        Arg(Expected::Text(format!("{self:?}")))
    }
}

/// An argument that matches any value.
///
/// # Examples
///
/// ```
/// use athenna_ioc::mock::Match;
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Mailer;
///
/// #[service]
/// impl Mailer {
///     fn send(&self, to: &str, subject: &str) {}
/// }
///
/// let send = Mailer::mock().send().returns(());
///
/// Ioc::get::<Mailer>().send("ana@example.com", "Welcome");
///
/// send.assert_called_with("ana@example.com", Match::any());
/// ```
pub struct Match;

impl Match {
    /// Any value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::mock::Match;
    ///
    /// let _ = Match::any();
    /// ```
    pub fn any() -> AnyValue {
        AnyValue
    }
}

/// What [`Match::any()`] returns.
#[derive(Clone, Copy)]
pub struct AnyValue;

// `AnyValue` has no `Debug`, so this does not overlap the `impl` for every `T: Debug`.
impl IntoArg for AnyValue {
    fn into_arg(self) -> Arg {
        Arg(Expected::Any)
    }
}

/// What `Type::mock().method()` returns for a method that a test cannot replace: a
/// generic one, a `const fn`, or one that returns a reference. The compiler says why.
///
/// Replace the whole service with [`Ioc::instance()`](crate::Ioc::instance) instead.
#[derive(Debug)]
pub struct NotReplaceable;

/// Put back every method that a test replaced.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_ioc::prelude::*;
///
/// #[service]
/// struct Clock;
///
/// #[service]
/// impl Clock {
///     fn hour(&self) -> u8 {
///         12
///     }
/// }
///
/// Clock::mock().hour().returns(9);
///
/// athenna_ioc::mock::restore_all();
///
/// assert_eq!(Ioc::get::<Clock>().hour(), 12);
/// ```
pub fn restore_all() {
    MOCKS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

/// The body of an `async` method, with its output written, so `?` knows its error.
#[doc(hidden)]
pub fn output<R, F: std::future::Future<Output = R>>(body: F) -> F {
    body
}

/// The key of a method: the type of the function itself, unique in the program.
#[doc(hidden)]
pub fn id_of<F: 'static>(_: &F) -> TypeId {
    TypeId::of::<F>()
}

/// Start replacing a method. Its earlier mock, if any, stops.
#[doc(hidden)]
pub fn when<R: 'static, C>(id: TypeId, label: &'static str) -> When<R, C> {
    let entry = Arc::new(Entry {
        label,
        rules: Mutex::new(Rules {
            every: None,
            calls: BTreeMap::new(),
            arguments: Vec::new(),
            argument_calls: Vec::new(),
        }),
        calls: Arc::default(),
    });

    MOCKS
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id, Arc::clone(&entry) as Arc<dyn Any + Send + Sync>);
    ACTIVE.store(true, Ordering::Relaxed);

    When {
        id,
        entry,
        selector: Selector::Every,
        kind: PhantomData,
    }
}

/// What a call of a method with a mock does.
#[doc(hidden)]
pub enum Reply<R> {
    /// Returns the value itself.
    Value(R, Returned),
    /// Calls a `Box<dyn Fn(arguments) -> R>` with the arguments.
    WithArguments(Kept, Returned),
    /// Runs the method itself.
    Itself(Returned),
}

/// Where a call keeps what it returned, shared by the copies of the call.
#[derive(Clone, Default)]
#[doc(hidden)]
pub struct Returned(Arc<OnceLock<Option<Kept>>>);

impl Returned {
    /// Keep what the call returned: `None` when its type has no `Clone`.
    #[doc(hidden)]
    pub fn set(&self, value: Option<Kept>) {
        let _ = self.0.set(value);
    }
}

/// What the arguments of a call left: a copy of each one, and its text.
#[doc(hidden)]
pub type Arguments = (Vec<Option<Kept>>, Vec<Option<String>>);

/// What this call does, when the method has a mock.
#[doc(hidden)]
pub fn intercept<R: 'static>(
    id: TypeId,
    arguments: impl FnOnce() -> Arguments,
) -> Option<Reply<R>> {
    if !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }

    let entry = MOCKS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .cloned()?;
    let entry = entry.downcast_ref::<Entry<R>>()?;
    let (values, texts) = arguments();
    let returned = Returned::default();
    let call = Call {
        order: ORDER.fetch_add(1, Ordering::Relaxed),
        values,
        texts,
        returned: returned.clone(),
    };
    let answer = {
        let rules = entry.rules.lock().unwrap_or_else(PoisonError::into_inner);
        let (number, argument_call) = {
            let mut calls = entry.calls.lock().unwrap_or_else(PoisonError::into_inner);

            calls.push(call.clone());

            // One call among the ones with these arguments, the newest rule first.
            let argument_call = rules
                .argument_calls
                .iter()
                .rev()
                .find(|(arguments, number, _)| {
                    call.matches(arguments)
                        && calls
                            .iter()
                            .filter(|other| other.matches(arguments))
                            .count()
                            == *number
                })
                .map(|(_, _, answer)| answer);

            (calls.len(), argument_call)
        };

        // One call of some arguments first, then one call, then the arguments (the newest
        // rule first), then every call.
        argument_call
            .or_else(|| rules.calls.get(&number))
            .or_else(|| {
                rules
                    .arguments
                    .iter()
                    .rev()
                    .find(|(arguments, _)| call.matches(arguments))
                    .map(|(_, answer)| answer)
            })
            .or(rules.every.as_ref())
            .cloned()
    };

    // The answer runs without a lock, so it may call another mock.
    Some(match answer {
        Some(Answer::Value(answer)) => Reply::Value(answer(), returned),
        Some(Answer::WithArguments(answer)) => Reply::WithArguments(answer, returned),
        Some(Answer::Itself) | None => Reply::Itself(returned),
    })
}

/// An argument, written with `Debug` when its type has it.
#[doc(hidden)]
pub struct Text<'a, T: ?Sized>(pub &'a T);

/// Chosen first, for a type with `Debug`.
#[doc(hidden)]
pub trait ViaDebug {
    /// The argument as `{:?}` writes it.
    fn text(&self) -> Option<String>;
}

impl<T: Debug + ?Sized> ViaDebug for &Text<'_, T> {
    fn text(&self) -> Option<String> {
        Some(format!("{:?}", self.0))
    }
}

/// Chosen when the type has no `Debug`.
#[doc(hidden)]
pub trait ViaNothing {
    /// Nothing.
    fn text(&self) -> Option<String>;
}

impl<T: ?Sized> ViaNothing for Text<'_, T> {
    fn text(&self) -> Option<String> {
        None
    }
}

/// An argument written `&T`: a copy of the `T` is kept, as `String` for `&str`.
#[doc(hidden)]
pub struct Borrowed<'a, T: ?Sized>(pub &'a T);

/// An argument received by value: a clone is kept.
#[doc(hidden)]
pub struct Owned<'a, T: ?Sized>(pub &'a T);

/// Chosen first for `&T`, when `T` has `ToOwned`.
#[doc(hidden)]
pub trait KeepOwned {
    /// A copy of the argument.
    fn keep(&self) -> Option<Kept>;
}

impl<T: ?Sized + ToOwned> KeepOwned for &Borrowed<'_, T>
where
    T::Owned: Send + Sync + 'static,
{
    fn keep(&self) -> Option<Kept> {
        Some(Arc::new(self.0.to_owned()))
    }
}

/// Chosen first for a value, when it has `Clone`.
#[doc(hidden)]
pub trait KeepClone {
    /// A copy of the argument.
    fn keep(&self) -> Option<Kept>;
}

impl<T: Clone + Send + Sync + 'static> KeepClone for &Owned<'_, T> {
    fn keep(&self) -> Option<Kept> {
        Some(Arc::new(self.0.clone()))
    }
}

/// Chosen when the argument cannot be copied.
#[doc(hidden)]
pub trait KeepNothing {
    /// Nothing.
    fn keep(&self) -> Option<Kept>;
}

impl<T: ?Sized> KeepNothing for Borrowed<'_, T> {
    fn keep(&self) -> Option<Kept> {
        None
    }
}

impl<T: ?Sized> KeepNothing for Owned<'_, T> {
    fn keep(&self) -> Option<Kept> {
        None
    }
}
