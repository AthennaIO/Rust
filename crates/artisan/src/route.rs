//! Commands written as a function, with `Artisan::route()`.

use std::future::Future;
use std::ops::Deref;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex, PoisonError};

use athenna_common::{Exception, Result};

use crate::ArtisanError;
use crate::command::Context;
use crate::read::Number;
use crate::spec::{Field, Input, Name, Problem, Registration, Running, Shape, Spec};

/// The function of a route.
type Handler = Arc<dyn Fn(RouteCommand) -> Running + Send + Sync>;

/// Every route, in the order they were written.
static ROUTES: Mutex<Vec<Written>> = Mutex::new(Vec::new());

/// A route as it was written, and the registration made from it.
struct Written {
    name: String,
    description: String,
    arguments: Vec<Part>,
    options: Vec<Part>,
    load_app: bool,
    stay_alive: bool,
    env: Option<String>,
    handler: Handler,
    /// Whether the last part added is an option, for `.default()`.
    last_is_option: bool,
    /// The first mistake of the definition, shown when the program runs.
    mistake: Option<String>,
    /// Made once, and again after a change.
    registration: Option<&'static Registration>,
}

/// An argument or an option of a route.
struct Part {
    name: String,
    description: String,
    shape: Shape,
    short: Option<char>,
    default: Option<String>,
}

/// A command written as a function, from [`Artisan::route()`](crate::Artisan::route). Each
/// method changes the command at once, so the chain needs no end.
///
/// The function runs once for each call, so a value that it keeps goes in with a clone:
/// `move |command| { let name = name.clone(); async move { .. } }`. An `async move` closure
/// that keeps a value does not compile.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
///
/// Artisan::route("greet", async |command| {
///     let name: String = command.argument("name")?;
///
///     command.logger.success(format!("Hello, {name}!"));
///
///     Ok(())
/// })
/// .description("Greet somebody.")
/// .argument("<name>", "Who to greet.");
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Route {
    index: usize,
}

impl Route {
    /// Write a route. Only [`Artisan::route()`](crate::Artisan::route) calls it.
    pub(crate) fn new<F, Fut>(name: &str, handler: F) -> Self
    where
        F: Fn(RouteCommand) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let handler: Handler = Arc::new(move |command| -> Running { Box::pin(handler(command)) });
        let mut routes = routes();

        routes.push(Written::new(name, handler));

        Self {
            index: routes.len() - 1,
        }
    }

    /// The description of the command, shown in `list` and `--help`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("cache:clear", async |_| Ok(())).description("Remove every value of the cache.");
    /// ```
    pub fn description(self, description: impl Into<String>) -> Self {
        let description = description.into();

        self.change(|route| route.description = description)
    }

    /// Add an argument: `<name>` is required, `[name]` may be missing, and `<name...>` or
    /// `[name...]` takes the rest of the values.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("files:copy", async |command| {
    ///     let target: String = command.argument("target")?;
    ///     let files: Vec<String> = command.argument("files")?;
    ///
    ///     command.logger.info(format!("{} files to {target}", files.len()));
    ///
    ///     Ok(())
    /// })
    /// .argument("<target>", "The folder.")
    /// .argument("[files...]", "The files to copy.");
    /// ```
    pub fn argument(self, signature: &str, description: impl Into<String>) -> Self {
        let description = description.into();

        self.change(|route| route.add_argument(signature, description))
    }

    /// Add an option: `--force` is a flag, `--level <level>` takes a value, `--tag <tag...>`
    /// takes one value each time it is given, and `-f, --force` adds a letter.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("db:seed", async |command| {
    ///     let force: bool = command.option("force")?;
    ///     let class: Option<String> = command.option("class")?;
    ///
    ///     Ok(())
    /// })
    /// .option("-f, --force", "Seed in production.")
    /// .option("--class <class>", "Only this seeder.");
    /// ```
    pub fn option(self, signature: &str, description: impl Into<String>) -> Self {
        let description = description.into();

        self.change(|route| route.add_option(signature, description))
    }

    /// The default of the argument or the option added just before, shown in `--help`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("log:level", async |command| {
    ///     let level: String = command.option("level")?;
    ///
    ///     command.logger.info(format!("The level is {level}"));
    ///
    ///     Ok(())
    /// })
    /// .option("--level <level>", "The level of the logs.")
    /// .default("info");
    /// ```
    pub fn default(self, default: impl Into<String>) -> Self {
        let default = default.into();

        self.change(|route| route.set_default(default))
    }

    /// Run the providers before the command, as `#[command("x", load_app)]`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("users:count", async |_| Ok(())).load_app();
    /// ```
    pub fn load_app(self) -> Self {
        self.change(|route| route.load_app = true)
    }

    /// Keep the application running after the command, until Ctrl+C or SIGTERM, as
    /// `#[command("x", stay_alive)]`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("queue:listen", async |_| Ok(())).load_app().stay_alive();
    /// ```
    pub fn stay_alive(self) -> Self {
        self.change(|route| route.stay_alive = true)
    }

    /// The `APP_ENV` of the command, when nothing else set one, as
    /// `#[command("x", env = "test")]`.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("test:prepare", async |_| Ok(())).env("test");
    /// ```
    pub fn env(self, env: impl Into<String>) -> Self {
        let env = env.into();

        self.change(|route| route.env = Some(env))
    }

    fn change(self, change: impl FnOnce(&mut Written)) -> Self {
        if let Some(route) = routes().get_mut(self.index) {
            change(route);
            route.registration = None;
        }

        self
    }
}

impl Written {
    fn new(name: &str, handler: Handler) -> Self {
        let mistake = if name.is_empty() || name.chars().any(char::is_whitespace) {
            Some("the name of a command has no spaces, as `account:exempt`".to_string())
        } else if name.starts_with('-') {
            Some("the name of a command does not start with `-`".to_string())
        } else if name == "help" {
            Some("`help` is a command of Athenna".to_string())
        } else {
            None
        };

        Self {
            name: name.to_string(),
            description: String::new(),
            arguments: Vec::new(),
            options: Vec::new(),
            load_app: false,
            stay_alive: false,
            env: None,
            handler,
            last_is_option: false,
            mistake,
            registration: None,
        }
    }

    fn add_argument(&mut self, signature: &str, description: String) {
        match argument(signature) {
            Ok((name, shape)) => {
                self.last_is_option = false;
                self.arguments.push(Part {
                    name,
                    description,
                    shape,
                    short: None,
                    default: None,
                });
            }
            Err(mistake) => self.fail(mistake),
        }
    }

    fn add_option(&mut self, signature: &str, description: String) {
        match option(signature) {
            Ok((name, shape, short)) => {
                self.last_is_option = true;
                self.options.push(Part {
                    name,
                    description,
                    shape,
                    short,
                    default: None,
                });
            }
            Err(mistake) => self.fail(mistake),
        }
    }

    fn set_default(&mut self, default: String) {
        let last = match self.last_is_option {
            true => self.options.last_mut(),
            false => self.arguments.last_mut(),
        };
        let mistake = match last {
            None => Some("`.default()` comes after `.argument()` or `.option()`"),
            Some(last) if last.shape == Shape::Flag => Some("a flag has no default"),
            Some(last) if last.shape == Shape::Many => {
                Some("a part that takes many values has no default")
            }
            Some(last) => {
                if last.shape == Shape::Optional {
                    last.shape = Shape::Single;
                }

                last.default = Some(default);

                None
            }
        };

        if let Some(mistake) = mistake {
            self.fail(mistake);
        }
    }

    /// Keep the first mistake.
    fn fail(&mut self, mistake: impl Into<String>) {
        self.mistake.get_or_insert_with(|| mistake.into());
    }
}

/// The command that a route receives: the values that were typed, and `logger` and
/// `prompt`, as `self` in a command.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
///
/// Artisan::route("user:create", async |command| {
///     let name: String = command.argument("name")?;
///     let admin = command.prompt.confirm("Is it an admin?").default(false).await?;
///
///     command.logger.success(format!("{name} created (admin: {admin})"));
///
///     Ok(())
/// })
/// .argument("<name>", "The name of the user.");
/// ```
pub struct RouteCommand {
    spec: &'static Spec,
    input: Input,
}

/// The values stay out, as one may be a secret typed in the wrong place.
impl std::fmt::Debug for RouteCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RouteCommand")
            .field("name", &self.spec.name)
            .finish_non_exhaustive()
    }
}

impl Deref for RouteCommand {
    type Target = Context;

    /// The `logger` and the `prompt`.
    fn deref(&self) -> &Context {
        Context::shared()
    }
}

impl RouteCommand {
    /// The value of an argument, as the type asks: `String` is required, `Option<String>`
    /// may be missing, `Vec<String>` has every value, and a number is checked.
    ///
    /// # Errors
    ///
    /// Fails when the route has no such argument, or when the value does not fit the type.
    /// The message never has the value.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("orders:show", async |command| {
    ///     let id: u32 = command.argument("id")?;
    ///     let format: Option<String> = command.argument("format")?;
    ///
    ///     Ok(())
    /// })
    /// .argument("<id>", "The order.")
    /// .argument("[format]", "`json` or `table`.");
    /// ```
    pub fn argument<T: RouteValue>(&self, name: &str) -> Result<T> {
        let field = self
            .spec
            .arguments
            .iter()
            .find(|field| field.name == name)
            .ok_or_else(|| self.missing(&format!("argument `{name}`")))?;

        T::read(&self.input, Name::Argument(field.name), field)
    }

    /// The value of an option, as the type asks: `bool` for a flag, `String` with a
    /// `.default()`, `Option<String>` when it may be missing, `Vec<String>` for every value,
    /// and a number is checked.
    ///
    /// # Errors
    ///
    /// Fails when the route has no such option, or when the value does not fit the type.
    /// The message never has the value.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::prelude::*;
    ///
    /// Artisan::route("users:list", async |command| {
    ///     let limit: u32 = command.option("limit")?;
    ///     let tags: Vec<String> = command.option("tag")?;
    ///
    ///     Ok(())
    /// })
    /// .option("--limit <limit>", "How many.")
    /// .default("10")
    /// .option("--tag <tag...>", "Only with this tag.");
    /// ```
    pub fn option<T: RouteValue>(&self, name: &str) -> Result<T> {
        let field = self
            .spec
            .options
            .iter()
            .find(|field| field.name == name)
            .ok_or_else(|| self.missing(&format!("option `--{name}`")))?;

        T::read(&self.input, Name::Option(field.name), field)
    }

    fn missing(&self, what: &str) -> Exception {
        ArtisanError::InvalidRoute {
            name: self.spec.name.to_string(),
            message: format!("it has no {what}"),
        }
        .into()
    }
}

/// A type that [`RouteCommand::argument()`] and [`RouteCommand::option()`] give: a text, a
/// number, a `bool`, or an `Option` or a `Vec` of a text or a number.
#[diagnostic::on_unimplemented(
    message = "a route cannot read `{Self}`",
    note = "use `String`, a number, `bool`, or an `Option` or a `Vec` of them"
)]
pub trait RouteValue: Sized {
    /// Read the value of a field.
    #[doc(hidden)]
    fn read(input: &Input, name: Name, field: &Field) -> Result<Self>;
}

/// A text or a number: one value of a field.
#[doc(hidden)]
pub trait RouteText: Sized {
    /// Read the text.
    fn parse(text: &str) -> Result<Self, Problem>;
}

impl RouteText for String {
    fn parse(text: &str) -> Result<Self, Problem> {
        Ok(text.to_string())
    }
}

impl RouteText for PathBuf {
    fn parse(text: &str) -> Result<Self, Problem> {
        Ok(PathBuf::from(text))
    }
}

macro_rules! numbers {
    ($($type:ty),*) => {
        $(impl RouteText for $type {
            fn parse(text: &str) -> Result<Self, Problem> {
                <$type as FromStr>::from_str(text).map_err(|_| {
                    if <$type as Number>::WHOLE { Problem::WholeNumber } else { Problem::Number }
                })
            }
        })*
    };
}

numbers!(
    u8, u16, u32, u64, u128, usize, i8, i16, i32, i64, i128, isize, f32, f64
);

impl<T: RouteText> RouteValue for T {
    fn read(input: &Input, name: Name, field: &Field) -> Result<Self> {
        crate::read::single(input, name, field.default, T::parse)
    }
}

impl<T: RouteText> RouteValue for Option<T> {
    fn read(input: &Input, name: Name, field: &Field) -> Result<Self> {
        match (input.texts(name), field.default) {
            (None, Some(_)) => crate::read::single(input, name, field.default, T::parse).map(Some),
            _ => crate::read::optional(input, name, T::parse),
        }
    }
}

impl<T: RouteText> RouteValue for Vec<T> {
    fn read(input: &Input, name: Name, _: &Field) -> Result<Self> {
        crate::read::many(input, name, T::parse)
    }
}

impl RouteValue for bool {
    fn read(input: &Input, name: Name, _: &Field) -> Result<Self> {
        Ok(crate::read::flag(input, name))
    }
}

/// The routes as commands, made once for each change.
///
/// # Errors
///
/// [`ArtisanError::InvalidRoute`] with the first route that has a mistake.
pub(crate) fn registrations() -> Result<Vec<&'static Registration>, ArtisanError> {
    let mut routes = routes();
    let mut made = Vec::with_capacity(routes.len());

    for route in routes.iter_mut() {
        if let Some(message) = &route.mistake {
            return Err(ArtisanError::InvalidRoute {
                name: route.name.clone(),
                message: message.clone(),
            });
        }

        if let Some(message) = mistake_of(route) {
            return Err(ArtisanError::InvalidRoute {
                name: route.name.clone(),
                message,
            });
        }

        let registration = match route.registration {
            Some(registration) => registration,
            None => register(route),
        };

        route.registration = Some(registration);
        made.push(registration);
    }

    Ok(made)
}

/// Whether a route has this name.
pub(crate) fn has(name: &str) -> bool {
    routes().iter().any(|route| route.name == name)
}

/// The path of a route, as a duplicated name shows it.
pub(crate) fn path() -> &'static str {
    "Artisan::route"
}

/// Run the route of the command that was read.
fn run(input: Input) -> Running {
    let found = routes()
        .iter()
        .rev()
        .find(|route| route.name == input.command)
        .and_then(|route| Some((route.handler.clone(), route.registration?.spec)));

    match found {
        Some((handler, spec)) => handler(RouteCommand { spec, input }),
        None => Box::pin(async { Err(Exception::new("the route is gone")) }),
    }
}

/// The order of the arguments and the names, as `#[command]` checks them.
fn mistake_of(route: &Written) -> Option<String> {
    let mut optional = false;
    let mut many = false;

    for argument in &route.arguments {
        if many {
            return Some(format!(
                "the argument `{}` comes after one that takes the rest",
                argument.name
            ));
        }

        let is_optional = argument.shape == Shape::Optional || argument.default.is_some();

        if optional && !is_optional && argument.shape == Shape::Single {
            return Some(format!(
                "the required argument `{}` comes after an optional one",
                argument.name
            ));
        }

        optional |= is_optional || argument.shape == Shape::Many;
        many |= argument.shape == Shape::Many;
    }

    for parts in [&route.arguments, &route.options] {
        for (index, part) in parts.iter().enumerate() {
            if parts[..index].iter().any(|other| other.name == part.name) {
                return Some(format!("`{}` is given twice", part.name));
            }
        }
    }

    for (index, option) in route.options.iter().enumerate() {
        if option.short.is_some()
            && route.options[..index]
                .iter()
                .any(|other| other.short == option.short)
        {
            return Some(format!(
                "another option has the letter of `--{}`",
                option.name
            ));
        }
    }

    None
}

/// The registration of a route, kept for the rest of the program.
fn register(route: &Written) -> &'static Registration {
    let fields = |parts: &[Part]| -> &'static [Field] {
        let fields: Vec<Field> = parts
            .iter()
            .map(|part| Field {
                name: leak(&part.name),
                description: leak(&part.description),
                shape: part.shape,
                short: part.short,
                default: part.default.as_deref().map(leak),
                choices: Vec::new,
                check: |_| None,
            })
            .collect();

        Vec::leak(fields)
    };
    let spec = Box::leak(Box::new(Spec {
        name: leak(&route.name),
        description: leak(&route.description),
        arguments: fields(&route.arguments),
        options: fields(&route.options),
        load_app: route.load_app,
        stay_alive: route.stay_alive,
        env: route.env.as_deref().map(leak),
    }));

    Box::leak(Box::new(Registration { spec, path, run }))
}

fn leak(text: &str) -> &'static str {
    String::leak(text.to_string())
}

fn routes() -> std::sync::MutexGuard<'static, Vec<Written>> {
    ROUTES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `<name>`, `[name]`, `<name...>` or `[name...]`.
fn argument(signature: &str) -> Result<(String, Shape), String> {
    let wrong =
        || format!("`{signature}` is not an argument: write `<name>`, `[name]` or `<name...>`");
    let signature = signature.trim();
    let (inside, required) = if let Some(inside) = signature
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        (inside, true)
    } else if let Some(inside) = signature
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        (inside, false)
    } else {
        return Err(wrong());
    };
    let (name, many) = match inside.strip_suffix("...") {
        Some(name) => (name, true),
        None => (inside, false),
    };

    if !is_name(name) {
        return Err(wrong());
    }

    let shape = match (many, required) {
        (true, _) => Shape::Many,
        (false, true) => Shape::Single,
        (false, false) => Shape::Optional,
    };

    Ok((name.to_string(), shape))
}

/// `--name`, `--name <value>`, `--name [value]` or `--name <value...>`, with `-n, ` before.
fn option(signature: &str) -> Result<(String, Shape, Option<char>), String> {
    let wrong = || {
        format!("`{signature}` is not an option: write `--name`, `-n, --name` or `--name <value>`")
    };
    let mut short = None;
    let mut long = None;
    let mut value = None;

    for word in signature
        .split([',', ' ', '|'])
        .filter(|word| !word.is_empty())
    {
        if let Some(name) = word.strip_prefix("--") {
            if long.is_some() || !is_name(name) {
                return Err(wrong());
            }

            long = Some(name.to_string());
        } else if let Some(letter) = word.strip_prefix('-') {
            let mut letters = letter.chars();

            match (letters.next(), letters.next(), short, &long) {
                (Some(letter), None, None, None) if letter.is_ascii_alphanumeric() => {
                    short = Some(letter);
                }
                _ => return Err(wrong()),
            }
        } else if long.is_some() && value.is_none() {
            value = Some(argument(word).map_err(|_| wrong())?.1);
        } else {
            return Err(wrong());
        }
    }

    let Some(long) = long else {
        return Err(wrong());
    };

    if ["help", "version", "env"].contains(&long.as_str()) {
        return Err(format!("`--{long}` is an option of Athenna"));
    }

    if short == Some('h') {
        return Err("`-h` is an option of Athenna".to_string());
    }

    let shape = match value {
        None => Shape::Flag,
        Some(Shape::Many) => Shape::Many,
        Some(_) => Shape::Optional,
    };

    Ok((long, shape, short))
}

/// Letters, numbers, `-` and `_`, not starting with `-`.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|char| char.is_alphanumeric() || char == '-' || char == '_')
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn written(name: &str) -> Written {
        Written::new(
            name,
            Arc::new(|_| -> Running { Box::pin(async { Ok(()) }) }),
        )
    }

    /// The first mistake of a route, with its parts.
    fn mistake(name: &str, parts: &[(&str, &str)]) -> Option<String> {
        let mut route = written(name);

        for (kind, text) in parts {
            match *kind {
                "argument" => route.add_argument(text, String::new()),
                "option" => route.add_option(text, String::new()),
                _ => route.set_default((*text).to_string()),
            }
        }

        route.mistake.clone().or_else(|| mistake_of(&route))
    }

    #[test]
    fn the_first_mistake_of_a_route_is_kept() {
        let mistakes = [
            (
                "two words",
                vec![],
                "the name of a command has no spaces, as `account:exempt`",
            ),
            (
                "-x",
                vec![],
                "the name of a command does not start with `-`",
            ),
            ("help", vec![], "`help` is a command of Athenna"),
            (
                "x",
                vec![("default", "a")],
                "`.default()` comes after `.argument()` or `.option()`",
            ),
            (
                "x",
                vec![("option", "--force"), ("default", "a")],
                "a flag has no default",
            ),
            (
                "x",
                vec![("argument", "[files...]"), ("default", "a")],
                "a part that takes many values has no default",
            ),
            (
                "x",
                vec![("option", "--tag <tag...>"), ("default", "a")],
                "a part that takes many values has no default",
            ),
            (
                "x",
                vec![("argument", "[a]"), ("argument", "<b>")],
                "the required argument `b` comes after an optional one",
            ),
            (
                "x",
                vec![("argument", "[a]"), ("default", "Ana"), ("argument", "<b>")],
                "the required argument `b` comes after an optional one",
            ),
            (
                "x",
                vec![("argument", "<a...>"), ("argument", "[b]")],
                "the argument `b` comes after one that takes the rest",
            ),
            (
                "x",
                vec![("argument", "<a>"), ("argument", "<a>")],
                "`a` is given twice",
            ),
            (
                "x",
                vec![("option", "-f, --force"), ("option", "-f, --fast")],
                "another option has the letter of `--fast`",
            ),
            (
                "x",
                vec![("argument", "<a"), ("option", "force")],
                "`<a` is not an argument: write `<name>`, `[name]` or `<name...>`",
            ),
        ];

        for (name, parts, expected) in mistakes {
            assert_eq!(
                mistake(name, &parts).as_deref(),
                Some(expected),
                "{name} {parts:?}"
            );
        }
    }

    #[test]
    fn a_route_without_mistakes_has_none() {
        let parts = [
            ("argument", "<a>"),
            ("argument", "[b]"),
            ("default", "Ana"),
            ("argument", "[c...]"),
            ("option", "-f, --force"),
            ("option", "--level <level>"),
            ("default", "info"),
            ("option", "--tag <tag...>"),
        ];

        assert_eq!(mistake("account:exempt", &parts), None);
    }

    #[test]
    fn a_default_goes_to_the_last_part() {
        let mut route = written("x");

        route.add_argument("[name]", String::new());
        route.add_option("--level [level]", String::new());
        route.set_default("info".to_string());

        assert_eq!(route.arguments[0].default, None);
        assert_eq!(route.arguments[0].shape, Shape::Optional);
        assert_eq!(route.options[0].default.as_deref(), Some("info"));
        assert_eq!(route.options[0].shape, Shape::Single);
    }

    #[test]
    fn the_signature_of_an_argument_is_read() {
        assert_eq!(
            argument("<name>").unwrap(),
            ("name".to_string(), Shape::Single)
        );
        assert_eq!(
            argument("[name]").unwrap(),
            ("name".to_string(), Shape::Optional)
        );
        assert_eq!(
            argument("<files...>").unwrap(),
            ("files".to_string(), Shape::Many)
        );
        assert_eq!(
            argument("[files...]").unwrap(),
            ("files".to_string(), Shape::Many)
        );
        assert!(argument("name").is_err());
        assert!(argument("<name").is_err());
        assert!(argument("<two words>").is_err());
        assert!(argument("<>").is_err());
    }

    #[test]
    fn the_signature_of_an_option_is_read() {
        let read = |signature| option(signature).unwrap();

        assert_eq!(read("--force"), ("force".to_string(), Shape::Flag, None));
        assert_eq!(
            read("-f, --force"),
            ("force".to_string(), Shape::Flag, Some('f'))
        );
        assert_eq!(
            read("-f|--force"),
            ("force".to_string(), Shape::Flag, Some('f'))
        );
        assert_eq!(
            read("--level <level>"),
            ("level".to_string(), Shape::Optional, None)
        );
        assert_eq!(
            read("--level [level]"),
            ("level".to_string(), Shape::Optional, None)
        );
        assert_eq!(
            read("-t, --tag <tag...>"),
            ("tag".to_string(), Shape::Many, Some('t'))
        );
        assert!(option("force").is_err());
        assert!(option("-ab, --force").is_err());
        assert!(option("--force <a> <b>").is_err());
        assert!(option("--force, -f").is_err());
        assert_eq!(
            option("--env <env>").unwrap_err(),
            "`--env` is an option of Athenna"
        );
        assert_eq!(
            option("-h, --hello").unwrap_err(),
            "`-h` is an option of Athenna"
        );
        assert_eq!(option("-v, --verbose").unwrap().2, Some('v'));
    }
}
