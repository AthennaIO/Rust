use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use athenna_common::__private::with_exposed_secrets;
use athenna_common::ObjectBuilder;
use linkme::distributed_slice;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::ConfigError;
use crate::error::{Problem, Problems, collect};

/// A struct that is built from the environment. `#[section]` implements it.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// #[section(nested)]
/// pub struct Limits {
///     #[env("DOCS_LIMIT", default = 60)]
///     pub per_minute: u32,
/// }
///
/// assert_eq!(Limits::from_env().per_minute, 60);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a section",
    note = "give the field `#[env(\"NAME\")]` or `#[default(value)]`, or put `#[section(nested)]` on its struct"
)]
pub trait FromEnv: Sized {
    /// Read the struct from the environment. A missing or wrong variable takes its
    /// default, and the boot lists it as a problem.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// let app = App::from_env();
    ///
    /// assert_eq!(app.locale, "en");
    /// ```
    fn from_env() -> Self;
}

/// A section of the configuration, with its key. `#[section]` implements it.
pub trait ConfigSection: FromEnv + Serialize + DeserializeOwned + Send + Sync + 'static {
    /// The key of the section, as `services.billing`.
    const KEY: &'static str;
}

/// A section that was read. It works as the struct itself: `section.url`.
///
/// It is shared, so reading a section never copies it.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let app: Section<App> = Config::get::<App>();
///
/// assert_eq!(app.locale, "en");
/// ```
pub struct Section<T>(Arc<T>);

impl<T> Deref for Section<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> AsRef<T> for Section<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T> Clone for Section<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: Debug> Debug for Section<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The section itself, as [`Config::get()`] reads it. So a field `Section<App>` of a
/// service reads its section when the service is created.
///
/// # Examples
///
/// ```
/// # use athenna_config::prelude::*;
/// let app = Section::<App>::default();
///
/// assert_eq!(app.locale, "en");
/// ```
impl<T: ConfigSection> Default for Section<T> {
    fn default() -> Self {
        Config::get::<T>()
    }
}

type Typed = Arc<dyn Any + Send + Sync>;

/// Read a section again from its raw values, and write it back as raw values.
type Rebuild = fn(&Value) -> Result<(Typed, Value), serde_json::Error>;

/// A section in the list of the application. The macros write it.
#[doc(hidden)]
pub struct Registration {
    key: &'static str,
    type_id: fn() -> TypeId,
    build: fn() -> Built,
    is_function: bool,
}

impl Registration {
    /// A struct with `#[section]`.
    #[doc(hidden)]
    pub const fn section<T: ConfigSection>() -> Self {
        Self {
            key: T::KEY,
            type_id: TypeId::of::<T>,
            build: Built::section::<T>,
            is_function: false,
        }
    }

    /// A function with `#[config]`, which takes the place of the struct.
    #[doc(hidden)]
    pub const fn function<T: ConfigSection>(build: fn() -> Built) -> Self {
        Self {
            key: T::KEY,
            type_id: TypeId::of::<T>,
            build,
            is_function: true,
        }
    }
}

/// Every section of the crates that the application uses.
#[doc(hidden)]
#[distributed_slice]
pub static SECTIONS: [Registration];

/// A section that was just built, with the problems found.
#[doc(hidden)]
pub struct Built {
    entry: Entry,
    problems: Vec<Problem>,
}

impl Built {
    /// Build `T` with `build`, writing down its problems.
    #[doc(hidden)]
    pub fn of<T: ConfigSection>(build: impl FnOnce() -> T) -> Self {
        let (value, problems) = Building::run::<T, _>(|| collect(build));

        Self {
            entry: Entry::new(value),
            problems,
        }
    }

    fn section<T: ConfigSection>() -> Self {
        Self::of(T::from_env)
    }
}

struct Entry {
    key: &'static str,
    typed: Typed,
    /// The values of the section, secrets included, for `set()` and `is()`.
    raw: Value,
    rebuild: Rebuild,
}

impl Entry {
    fn new<T: ConfigSection>(value: T) -> Self {
        let raw = expose(&value);

        Self {
            key: T::KEY,
            typed: Arc::new(value),
            raw,
            rebuild: rebuild::<T>,
        }
    }
}

/// The JSON of a value, with the real secrets. It only stays in this store.
fn expose<T: Serialize>(value: &T) -> Value {
    with_exposed_secrets(|| serde_json::to_value(value)).unwrap_or(Value::Null)
}

fn rebuild<T: ConfigSection>(raw: &Value) -> Result<(Typed, Value), serde_json::Error> {
    let value = T::deserialize(raw)?;
    let raw = expose(&value);

    Ok((Arc::new(value), raw))
}

thread_local! {
    /// The sections that this thread is building, so one that reads itself stops.
    static BUILDING: RefCell<Vec<TypeId>> = const { RefCell::new(Vec::new()) };
}

struct Building;

impl Building {
    fn run<T: 'static, R>(build: impl FnOnce() -> R) -> R {
        /// Takes the section out of the list, even if `build` panics.
        struct Done;

        impl Drop for Done {
            fn drop(&mut self) {
                BUILDING.with(|building| building.borrow_mut().pop());
            }
        }

        BUILDING.with(|building| building.borrow_mut().push(TypeId::of::<T>()));

        let _done = Done;

        build()
    }

    fn contains(id: TypeId) -> bool {
        BUILDING.with(|building| building.borrow().contains(&id))
    }
}

static STORE: RwLock<BTreeMap<TypeId, Entry>> = RwLock::new(BTreeMap::new());

/// Changes on each write of the store.
static VERSION: AtomicU64 = AtomicU64::new(0);

fn read() -> RwLockReadGuard<'static, BTreeMap<TypeId, Entry>> {
    STORE.read().unwrap_or_else(PoisonError::into_inner)
}

fn write() -> RwLockWriteGuard<'static, BTreeMap<TypeId, Entry>> {
    let store = STORE.write().unwrap_or_else(PoisonError::into_inner);

    // While the lock is held, so who reads the new number waits for the new values.
    VERSION.fetch_add(1, Ordering::AcqRel);

    store
}

/// A number that changes each time a section is set, read or built again. A package may
/// keep a copy of what it built from a section while the number does not change, so the
/// hot path of a log takes no lock.
#[doc(hidden)]
pub fn version() -> u64 {
    VERSION.load(Ordering::Acquire)
}

/// The sections that a thread already read, and the [`version`] they are of.
struct Known {
    version: u64,
    sections: Vec<(TypeId, Typed)>,
}

thread_local! {
    /// A request reads its sections many times, so each thread keeps its own copy: it takes
    /// no lock and searches no map while nothing changes.
    static KNOWN: RefCell<Known> = const {
        RefCell::new(Known { version: 0, sections: Vec::new() })
    };
}

impl Known {
    /// A section of the store, if it was already built.
    fn find(id: TypeId) -> Option<Typed> {
        let stored = || read().get(&id).map(|entry| Arc::clone(&entry.typed));

        KNOWN
            .try_with(|known| {
                // It is taken only when dropping an old section reads another one.
                let Ok(mut known) = known.try_borrow_mut() else {
                    return stored();
                };
                // Before the store is read: a change after it is another number, so what is
                // kept here is never older than its number says.
                let version = version();

                if known.version != version {
                    known.sections.clear();
                    known.version = version;
                }

                if let Some((_, typed)) = known.sections.iter().find(|(each, _)| *each == id) {
                    return Some(Arc::clone(typed));
                }

                let typed = stored()?;

                known.sections.push((id, Arc::clone(&typed)));

                Some(typed)
            })
            .unwrap_or_else(|_| stored())
    }
}

/// The registration that builds a type: a `#[config]` function before the struct.
fn registration(id: TypeId) -> Option<&'static Registration> {
    let mut found = SECTIONS.iter().filter(|section| (section.type_id)() == id);
    let first = found.next()?;

    Some(match first.is_function {
        true => first,
        false => found.find(|section| section.is_function).unwrap_or(first),
    })
}

/// The section of a key, and the rest of the key inside it.
fn section_of(key: &str) -> Result<(&'static Registration, &str), ConfigError> {
    let found = SECTIONS
        .iter()
        .filter(|section| {
            key == section.key
                || key
                    .strip_prefix(section.key)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
        .max_by_key(|section| section.key.len());

    match found {
        Some(section) => {
            let section = registration((section.type_id)()).unwrap_or(section);
            let rest = key[section.key.len()..].trim_start_matches('.');

            Ok((section, rest))
        }
        None => Err(ConfigError::UnknownKey {
            key: key.to_string(),
            hint: "no section has this name".to_string(),
        }),
    }
}

/// Build the section, when this is the first time it is read.
fn load(section: &Registration) {
    let id = (section.type_id)();

    if read().contains_key(&id) {
        return;
    }

    let built = (section.build)();

    write().entry(id).or_insert(built.entry);
}

/// What `set()`, `push()` and `delete()` do.
enum Change {
    Set(Value),
    SafeSet(Value),
    Push(Value),
    Delete,
}

/// The configuration of the application, in sections with types.
///
/// A section is a struct with `#[section]`, read from the environment. Code reads its
/// fields with [`Config::get()`]. Tests change one value by its key with
/// [`Config::set()`], which checks the name and the type.
pub struct Config;

impl Config {
    /// Read a section. The first read builds it from the environment, and the next ones
    /// share it.
    ///
    /// It never fails: before the boot, a missing or wrong variable takes its default.
    /// [`Config::load()`] is what stops the application in that case.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// let app = Config::get::<App>();
    ///
    /// if app.environment.is_production() {
    ///     println!("{} is in production", app.name);
    /// }
    /// ```
    pub fn get<T: ConfigSection>() -> Section<T> {
        let id = TypeId::of::<T>();

        if let Some(Ok(value)) = Known::find(id).map(|typed| typed.downcast::<T>()) {
            return Section(value);
        }

        // A `#[config]` function that reads its own section gets the one of the
        // environment, instead of reading itself forever.
        if Building::contains(id) {
            return Section(Arc::new(T::from_env()));
        }

        let built = registration(id).map_or_else(Built::section::<T>, |section| (section.build)());
        let typed = Arc::clone(&write().entry(id).or_insert(built.entry).typed);

        match typed.downcast::<T>() {
            Ok(value) => Section(value),
            Err(_) => Section(Arc::new(T::from_env())),
        }
    }

    /// Read every section of the application from the environment, as the boot does.
    ///
    /// The sections already read are read again, and the changes of `set()` are lost.
    ///
    /// # Errors
    ///
    /// Fails with all the problems at once: missing variables with `required`, values
    /// that do not convert, and two sections with the same key. The messages have the
    /// names, never the values.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// Config::load()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn load() -> Result<(), ConfigError> {
        let mut problems = Problems::default();
        let mut keys: BTreeMap<&str, TypeId> = BTreeMap::new();
        let mut functions: BTreeMap<TypeId, usize> = BTreeMap::new();

        for section in SECTIONS.iter() {
            let id = (section.type_id)();

            if *keys.entry(section.key).or_insert(id) != id {
                problems.push(Problem::SameKey {
                    key: section.key.to_string(),
                });
            }

            if section.is_function {
                *functions.entry(id).or_default() += 1;
            }
        }

        for section in SECTIONS.iter() {
            if functions.get(&(section.type_id)()) > Some(&1) {
                problems.push(Problem::SameKey {
                    key: section.key.to_string(),
                });
            }
        }

        let ids: Vec<TypeId> = keys.into_values().collect();
        let mut built = Vec::with_capacity(ids.len());

        for id in ids {
            if let Some(section) = registration(id) {
                let section = (section.build)();

                problems.extend(section.problems);
                built.push((id, section.entry));
            }
        }

        write().extend(built);

        match problems.is_empty() {
            true => Ok(()),
            false => Err(ConfigError::Invalid(problems)),
        }
    }

    /// Change one value of the configuration, by its key. The key uses the names of the
    /// fields, as `services.billing.api_key`, and the value must have the type of the
    /// field. A whole section, or a whole map, can be replaced too.
    ///
    /// # Errors
    ///
    /// Fails when no field has this key, or when the value has another type. Nothing
    /// changes then.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// #[section("docs_set.billing")]
    /// pub struct Billing {
    ///     #[env("DOCS_SET_BILLING_URL", default = "http://localhost:3300")]
    ///     pub url: String,
    /// }
    ///
    /// Config::set("docs_set.billing.url", "http://localhost:4000")?;
    ///
    /// assert_eq!(Config::get::<Billing>().url, "http://localhost:4000");
    /// assert!(Config::set("docs_set.billing.urll", "x").is_err());
    /// assert!(Config::set("docs_set.billing.url", 3000).is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn set(key: &str, value: impl Serialize) -> Result<(), ConfigError> {
        change(key, Change::Set(to_raw(key, &value)?))
    }

    /// Change one value only when it is empty: `None`, or a new entry of a map.
    ///
    /// # Errors
    ///
    /// The same as [`Config::set()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// #[section("docs_safe.billing")]
    /// pub struct Billing {
    ///     #[env("DOCS_SAFE_BILLING_URL", default = "http://localhost:3300")]
    ///     pub url: String,
    ///     #[env("DOCS_SAFE_BILLING_REGION")]
    ///     pub region: Option<String>,
    /// }
    ///
    /// Config::safe_set("docs_safe.billing.url", "http://localhost:4000")?;
    /// Config::safe_set("docs_safe.billing.region", "us")?;
    ///
    /// let billing = Config::get::<Billing>();
    ///
    /// assert_eq!(billing.url, "http://localhost:3300");
    /// assert_eq!(billing.region.as_deref(), Some("us"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn safe_set(key: &str, value: impl Serialize) -> Result<(), ConfigError> {
        change(key, Change::SafeSet(to_raw(key, &value)?))
    }

    /// Add a value to the end of a list. A list of values adds each of them, and a list
    /// that is `None` starts with them.
    ///
    /// # Errors
    ///
    /// Fails when the value is not a list, or when the item has another type.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// #[section("docs_push.cors")]
    /// pub struct Cors {
    ///     #[env("DOCS_PUSH_ORIGINS")]
    ///     pub origins: Vec<String>,
    /// }
    ///
    /// Config::push("docs_push.cors.origins", "https://example.com")?;
    ///
    /// assert_eq!(Config::get::<Cors>().origins, ["https://example.com"]);
    /// # Ok(())
    /// # }
    /// ```
    pub fn push(key: &str, value: impl Serialize) -> Result<(), ConfigError> {
        change(key, Change::Push(to_raw(key, &value)?))
    }

    /// Remove a value: an `Option` becomes `None`, and an entry of a map goes away.
    ///
    /// # Errors
    ///
    /// Fails when the section requires the value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// #[section("docs_delete.billing")]
    /// pub struct Billing {
    ///     #[env("DOCS_DELETE_BILLING_REGION", default = "us")]
    ///     pub region: Option<String>,
    /// }
    ///
    /// Config::delete("docs_delete.billing.region")?;
    ///
    /// assert_eq!(Config::get::<Billing>().region, None);
    /// # Ok(())
    /// # }
    /// ```
    pub fn delete(key: &str) -> Result<(), ConfigError> {
        change(key, Change::Delete)
    }

    /// Forget every section, with the changes of `set()`. The next read builds them
    /// again from the environment.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// #[section("docs_clear.billing")]
    /// pub struct Billing {
    ///     #[env("DOCS_CLEAR_BILLING_URL", default = "http://localhost:3300")]
    ///     pub url: String,
    /// }
    ///
    /// Config::set("docs_clear.billing.url", "http://localhost:4000")?;
    /// Config::clear();
    ///
    /// assert_eq!(Config::get::<Billing>().url, "http://localhost:3300");
    /// # Ok(())
    /// # }
    /// ```
    pub fn clear() {
        write().clear();
    }

    /// Check if a value is one of these.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// Config::set("app.environment", "local")?;
    ///
    /// assert!(Config::is("app.environment", ["local", "test"]));
    /// # Ok(())
    /// # }
    /// ```
    pub fn is<Item: Into<Value>>(key: &str, values: impl IntoIterator<Item = Item>) -> bool {
        Self::value(key).is_some_and(|value| wrap(value).is("value", values))
    }

    /// Check if a value is none of these.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// # fn main() -> Result<(), ConfigError> {
    /// Config::set("app.environment", "local")?;
    ///
    /// assert!(Config::is_not("app.environment", ["production"]));
    /// # Ok(())
    /// # }
    /// ```
    pub fn is_not<Item: Into<Value>>(key: &str, values: impl IntoIterator<Item = Item>) -> bool {
        !Self::is(key, values)
    }

    /// Check if a key exists and is not `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Config::exists("app.name"));
    /// assert!(!Config::exists("app.nothing"));
    /// ```
    pub fn exists(key: &str) -> bool {
        Self::value(key).is_some_and(|value| !value.is_null())
    }

    /// Check if a key does not exist, or is `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Config::not_exists("app.nothing"));
    /// ```
    pub fn not_exists(key: &str) -> bool {
        !Self::exists(key)
    }

    /// Check if all the keys exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Config::exists_all(&["app.name", "app.locale"]));
    /// ```
    pub fn exists_all(keys: &[&str]) -> bool {
        keys.iter().all(|key| Self::exists(key))
    }

    /// Check if none of the keys exist.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_config::prelude::*;
    /// assert!(Config::not_exists_all(&["app.nothing", "nothing.at.all"]));
    /// ```
    pub fn not_exists_all(keys: &[&str]) -> bool {
        keys.iter().all(|key| Self::not_exists(key))
    }

    /// The raw value of a key, secrets included. Only for the checks above.
    fn value(key: &str) -> Option<Value> {
        let (section, rest) = section_of(key).ok()?;

        load(section);

        let store = read();
        let raw = &store.get(&(section.type_id)())?.raw;

        find(raw, &parts(rest)).cloned()
    }
}

/// Read a key as `T`, for `#[value("key")]` of a service. Secrets are read with their value.
pub(crate) fn read_value<T: DeserializeOwned>(key: &str) -> Result<T, ConfigError> {
    let (section, rest) = section_of(key)?;

    load(section);

    let store = read();
    let path = parts(rest);
    let raw = &store
        .get(&(section.type_id)())
        .ok_or_else(|| unknown(key, ""))?
        .raw;
    let Some(value) = find(raw, &path) else {
        return Err(unknown(key, &hint(raw, &path, section.key)));
    };

    T::deserialize(value).map_err(|error| wrong_type(key, &error, false))
}

fn wrap(value: Value) -> ObjectBuilder {
    ObjectBuilder::from(Value::Object(Map::from_iter([(
        "value".to_string(),
        value,
    )])))
}

fn parts(rest: &str) -> Vec<&str> {
    rest.split('.').filter(|part| !part.is_empty()).collect()
}

fn find<'a>(mut value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    for part in path {
        value = match value {
            Value::Object(object) => object.get(*part)?,
            Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }

    Some(value)
}

fn to_raw(key: &str, value: &impl Serialize) -> Result<Value, ConfigError> {
    with_exposed_secrets(|| serde_json::to_value(value)).map_err(|_| ConfigError::WrongType {
        key: key.to_string(),
        expected: "a value that converts to JSON".to_string(),
    })
}

fn change(key: &str, change: Change) -> Result<(), ConfigError> {
    let (section, rest) = section_of(key)?;
    let path = parts(rest);

    load(section);

    let mut store = write();
    let Some(entry) = store.get_mut(&(section.type_id)()) else {
        return Err(unknown(key, "the section could not be read"));
    };
    let mut raw = entry.raw.clone();
    let deleting = matches!(change, Change::Delete);

    if !apply(&mut raw, &path, change, key)? {
        return Ok(());
    }

    let (typed, raw) = (entry.rebuild)(&raw).map_err(|error| wrong_type(key, &error, deleting))?;

    if path.last().is_some() && find(&raw, &path).is_none() && find(&entry.raw, &path).is_none() {
        return Err(unknown(key, &hint(&raw, &path, entry.key)));
    }

    entry.typed = typed;
    entry.raw = raw;

    Ok(())
}

/// Change the raw values. It returns `false` when there is nothing to change.
fn apply(raw: &mut Value, path: &[&str], change: Change, key: &str) -> Result<bool, ConfigError> {
    let Some((last, parents)) = path.split_last() else {
        return match change {
            Change::Set(value) => {
                *raw = value;
                Ok(true)
            }
            Change::SafeSet(_) => Ok(false),
            Change::Push(_) => Err(ConfigError::NotList {
                key: key.to_string(),
            }),
            Change::Delete => Err(ConfigError::Required {
                key: key.to_string(),
            }),
        };
    };

    let mut parent = raw;

    for part in parents {
        if parent.is_null() {
            *parent = Value::Object(Map::new());
        }

        parent = match parent {
            Value::Object(object) => object.entry(part.to_string()).or_insert(Value::Null),
            Value::Array(items) => {
                match part.parse::<usize>().ok().and_then(|at| items.get_mut(at)) {
                    Some(item) => item,
                    None => return Err(unknown(key, "the list has no such item")),
                }
            }
            _ => return Err(unknown(key, "a value above it has no keys inside")),
        };
    }

    if parent.is_null() {
        *parent = Value::Object(Map::new());
    }

    let Value::Object(object) = parent else {
        return Err(unknown(key, "a value above it has no keys inside"));
    };

    match change {
        Change::Set(value) => {
            object.insert(last.to_string(), value);
        }
        Change::SafeSet(value) => match object.get(*last) {
            Some(current) if !current.is_null() => return Ok(false),
            _ => {
                object.insert(last.to_string(), value);
            }
        },
        // A list of values adds each of them.
        Change::Push(value) => match object.entry(last.to_string()).or_insert(Value::Null) {
            Value::Array(items) => match value {
                Value::Array(values) => items.extend(values),
                value => items.push(value),
            },
            target @ Value::Null => {
                *target = match value {
                    Value::Array(values) => Value::Array(values),
                    value => Value::Array(vec![value]),
                }
            }
            _ => {
                return Err(ConfigError::NotList {
                    key: key.to_string(),
                });
            }
        },
        Change::Delete => {
            if object.shift_remove(*last).is_none() {
                return Ok(false);
            }
        }
    }

    Ok(true)
}

fn unknown(key: &str, hint: &str) -> ConfigError {
    ConfigError::UnknownKey {
        key: key.to_string(),
        hint: hint.to_string(),
    }
}

/// What the deepest object of the path has, to help with a wrong name.
fn hint(raw: &Value, path: &[&str], section: &str) -> String {
    let mut value = raw;
    let mut place = section.to_string();

    for part in path {
        match value.get(*part) {
            Some(inside) if inside.is_object() => {
                value = inside;
                place = format!("{place}.{part}");
            }
            _ => break,
        }
    }

    match value.as_object() {
        Some(object) if !object.is_empty() => {
            let names: Vec<_> = object.keys().map(|name| format!("`{name}`")).collect();

            format!("`{place}` has {}", names.join(", "))
        }
        _ => format!("`{place}` has no keys inside"),
    }
}

/// The error of a value with another type. serde writes the value in its message, so
/// only what it expected is kept.
fn wrong_type(key: &str, error: &serde_json::Error, deleting: bool) -> ConfigError {
    let message = error.to_string();
    let missing = message.strip_prefix("missing field ");

    if deleting && missing.is_some() {
        return ConfigError::Required {
            key: key.to_string(),
        };
    }

    // The name of a field is not a value, so it can be shown.
    let expected = match (missing, message.rsplit_once(", expected ")) {
        (Some(field), _) => format!("an object with {field}"),
        (None, Some((_, expected))) => expected.to_string(),
        (None, None) => "a value of another type".to_string(),
    };

    ConfigError::WrongType {
        key: key.to_string(),
        expected,
    }
}
