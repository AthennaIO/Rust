//! The questions of `self.prompt`.

#[cfg(feature = "testing")]
mod fake;
mod terminal;

use std::any::Any;
use std::borrow::Borrow;
use std::fmt::{self, Debug, Display, Formatter};
use std::future::{Future, IntoFuture};
use std::io::{BufRead, IsTerminal, Read, Write};
use std::pin::Pin;

use athenna_common::{Color, Exception, Result, Secret};
use athenna_logger::Stream;
use inquire::InquireError;

use crate::error::ArtisanError;
use crate::output;

#[cfg(feature = "testing")]
pub use fake::{FakeAnswer, PromptFake};

/// The longest answer read from the standard input: 1 MiB.
const LONGEST_ANSWER: u64 = 1024 * 1024;

/// What the terminal shows for the answer of `secret()`, whatever its length.
const HIDDEN: &str = "********";

/// The questions of a command, as `self.prompt`.
///
/// A question is asked by `.await`, and its options go before it. It runs on a thread of
/// its own, so the other tasks of the application keep running. In a terminal, it is drawn on
/// the standard error.
///
/// Without a terminal, each question reads one line of the standard input, as
/// `echo Ana | cargo artisan greet` does. An empty line takes the default. When the input
/// ends, the question takes its `.default()`, or fails with `E_NO_ANSWER`.
///
/// Ctrl+C or Esc cancels the question: the program exits with 130, and `Artisan::call()`
/// gives `ArtisanError::PromptCancelled` back.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::prelude::*;
/// use athenna_common::prelude::*;
///
/// /// Create a user.
/// #[command("user:create")]
/// struct CreateUser;
///
/// impl Command for CreateUser {
///     async fn handle(&mut self) -> Result<()> {
///         let name = self.prompt.input("What is the name?").default("Ana").await?;
///         let admin = self.prompt.confirm("Is it an admin?").default(false).await?;
///
///         self.logger.success(format!("User {name} created (admin: {admin})."));
///
///         Ok(())
///     }
/// }
/// ```
#[derive(Debug)]
pub struct CommandPrompt(pub(crate) ());

impl CommandPrompt {
    /// Ask for a text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let name = prompt
    ///     .input("What is your name?")
    ///     .validate(|name| match name.len() {
    ///         2.. => Ok(()),
    ///         _ => Err("The name must have 2 characters or more"),
    ///     })
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn input<'a>(&self, message: impl Into<String>) -> InputQuestion<'a> {
        InputQuestion(Question::new(message, Kind::Input, Vec::new(), text))
    }

    /// Ask for a text without showing it: each character is a `*`. The answer is a
    /// [`Secret`], so a log shows `***`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let password = prompt.secret("What is your password?").await?;
    ///
    /// assert_eq!(password.to_string(), "***");
    /// # let _ = password.expose();
    /// # Ok(())
    /// # }
    /// ```
    pub fn secret<'a>(&self, message: impl Into<String>) -> SecretQuestion<'a> {
        SecretQuestion(Question::new(
            message,
            Kind::Secret { mask: '*' },
            Vec::new(),
            text,
        ))
    }

    /// Ask for yes or no. Enter answers yes, unless `.default(false)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// if prompt.confirm("Are you a robot?").default(false).await? {
    ///     // ...
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn confirm<'a>(&self, message: impl Into<String>) -> ConfirmQuestion<'a> {
        ConfirmQuestion(Question::new(message, Kind::Confirm, Vec::new(), boolean))
    }

    /// Ask for a long text, written in the editor of `VISUAL` or `EDITOR`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let code = prompt.editor("Write a hello world").postfix(".rs").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn editor<'a>(&self, message: impl Into<String>) -> EditorQuestion<'a> {
        EditorQuestion(Question::new(
            message,
            Kind::Editor {
                postfix: ".txt".to_string(),
            },
            Vec::new(),
            text,
        ))
    }

    /// Ask to choose one of the choices. The answer is the value of the choice, of any type.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::{Choice, CommandPrompt};
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// #[derive(Clone)]
    /// enum Card {
    ///     Debit,
    ///     Credit,
    /// }
    ///
    /// let registry = prompt.list("Select your registry", ["npm", "pnpm", "yarn"]).await?;
    /// let card = prompt
    ///     .list(
    ///         "Select your card",
    ///         [Choice::new("Debit card").value(Card::Debit), Choice::new("Credit card").value(Card::Credit)],
    ///     )
    ///     .await?; // Card::Debit or Card::Credit
    /// # Ok(())
    /// # }
    /// ```
    pub fn list<'a, V: Clone + Send + Sync + 'static>(
        &self,
        message: impl Into<String>,
        choices: impl IntoIterator<Item = impl Into<Choice<V>>>,
    ) -> ListQuestion<'a, V> {
        let (labels, values, _) = Choice::split(choices);

        ListQuestion(Question::new(
            message,
            Kind::List {
                labels,
                page_size: PAGE_SIZE,
            },
            values,
            one,
        ))
    }

    /// Ask to choose any of the choices, with the space bar. The answer has the values of
    /// the choices, in their order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::{Choice, CommandPrompt};
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let roles = prompt
    ///     .checkbox("Select the roles", [Choice::new("customer").checked(), Choice::new("admin")])
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn checkbox<'a, V: Clone + Send + Sync + 'static>(
        &self,
        message: impl Into<String>,
        choices: impl IntoIterator<Item = impl Into<Choice<V>>>,
    ) -> CheckboxQuestion<'a, V> {
        let (labels, values, checked) = Choice::split(choices);

        CheckboxQuestion(Question::new(
            message,
            Kind::Checkbox {
                labels,
                page_size: PAGE_SIZE,
                checked,
            },
            values,
            many,
        ))
    }
}

/// How many choices a list shows at once, unless `.page_size()`.
const PAGE_SIZE: usize = 7;

/// A choice of `list()` or `checkbox()`. A text becomes a choice whose name is its value.
///
/// # Examples
///
/// ```
/// use athenna_artisan::Choice;
///
/// let choice = Choice::new("Credit card").value("credit").short("Credit");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Choice<V = String> {
    name: String,
    value: V,
    short: Option<String>,
    checked: bool,
    /// The value as a text, when it is a text or a number, so a line of the input or a fake
    /// answer finds it.
    key: Option<String>,
}

impl Choice {
    /// A choice that shows `name`, and gives it as the answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::Choice;
    ///
    /// let choice = Choice::new("debit");
    /// ```
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();

        Self {
            value: name.clone(),
            key: Some(name.clone()),
            name,
            short: None,
            checked: false,
        }
    }
}

impl<V> Choice<V> {
    /// Give `value` as the answer, instead of the name. It may be of any type, as an enum.
    /// The choices of one question have values of the same type, so a choice next to one with
    /// a value needs a value too.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::Choice;
    ///
    /// #[derive(Clone)]
    /// enum Card {
    ///     Debit,
    ///     Credit,
    /// }
    ///
    /// let cards = [Choice::new("Debit card").value(Card::Debit), Choice::new("Credit card").value(Card::Credit)];
    /// let others = [Choice::new("Debit card").value("debit"), Choice::new("Other").value("other")];
    /// ```
    pub fn value<U: Any>(self, value: U) -> Choice<U> {
        Choice {
            key: text_of(&value),
            value,
            name: self.name,
            short: self.short,
            checked: self.checked,
        }
    }

    /// Show `short` after the answer, instead of the name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::Choice;
    ///
    /// let choice = Choice::new("Debit card, paid at once").short("Debit");
    /// ```
    pub fn short(mut self, short: impl Into<String>) -> Self {
        self.short = Some(short.into());
        self
    }

    /// Start with the choice selected, in `checkbox()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::Choice;
    ///
    /// let choice = Choice::new("customer").checked();
    /// ```
    pub fn checked(mut self) -> Self {
        self.checked = true;
        self
    }

    /// The texts of the choices, their values, and which ones are checked.
    fn split(
        choices: impl IntoIterator<Item = impl Into<Self>>,
    ) -> (Vec<Label>, Vec<V>, Vec<usize>) {
        let mut labels = Vec::new();
        let mut values = Vec::new();
        let mut checked = Vec::new();

        for (index, choice) in choices.into_iter().map(Into::into).enumerate() {
            if choice.checked {
                checked.push(index);
            }

            labels.push(Label {
                name: choice.name,
                short: choice.short,
                key: choice.key,
            });
            values.push(choice.value);
        }

        (labels, values, checked)
    }
}

impl From<&str> for Choice {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for Choice {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

/// The value as a text, when it is a text, a number, a `char` or a `bool`.
fn text_of(value: &dyn Any) -> Option<String> {
    macro_rules! texts {
        ($($type:ty),*) => {
            $(
                if let Some(value) = value.downcast_ref::<$type>() {
                    return Some(value.to_string());
                }
            )*
        };
    }

    texts!(
        String,
        &'static str,
        char,
        bool,
        i8,
        i16,
        i32,
        i64,
        i128,
        isize,
        u8,
        u16,
        u32,
        u64,
        u128,
        usize,
        f32,
        f64
    );

    None
}

/// The texts of a choice, which go to the thread of the terminal.
#[derive(Debug, Clone)]
struct Label {
    name: String,
    short: Option<String>,
    key: Option<String>,
}

impl Label {
    /// What the terminal shows after the answer.
    fn shown(&self) -> &str {
        self.short.as_deref().unwrap_or(&self.name)
    }

    /// The choice with this value or this name.
    fn find(labels: &[Label], text: &str) -> Option<usize> {
        labels
            .iter()
            .position(|label| label.key.as_deref() == Some(text))
            .or_else(|| labels.iter().position(|label| label.name == text))
    }

    /// The choice with this value or name, or else this number, as `2` for the second one.
    fn pick(labels: &[Label], text: &str) -> Option<usize> {
        Self::find(labels, text).or_else(|| match text.parse::<usize>() {
            Ok(number) if (1..=labels.len()).contains(&number) => Some(number - 1),
            _ => None,
        })
    }
}

/// These choices in their order, each one once.
fn ordered(mut indexes: Vec<usize>) -> Vec<usize> {
    indexes.sort_unstable();
    indexes.dedup();
    indexes
}

/// What kind of question it is, with what each kind needs.
#[derive(Debug, Clone)]
enum Kind {
    Input,
    Secret {
        mask: char,
    },
    Confirm,
    Editor {
        postfix: String,
    },
    List {
        labels: Vec<Label>,
        page_size: usize,
    },
    Checkbox {
        labels: Vec<Label>,
        page_size: usize,
        /// The choices made with `Choice::checked()`.
        checked: Vec<usize>,
    },
}

/// An answer, before it takes the type of its question. A choice is its position.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answer {
    Text(String),
    Bool(bool),
    One(usize),
    Many(Vec<usize>),
}

impl Answer {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// Turn an answer into the value of its question, with the values of the choices.
type Convert<T, V> = fn(Answer, &[V]) -> Option<T>;

fn text<V>(answer: Answer, _: &[V]) -> Option<String> {
    match answer {
        Answer::Text(text) => Some(text),
        _ => None,
    }
}

fn boolean<V>(answer: Answer, _: &[V]) -> Option<bool> {
    match answer {
        Answer::Bool(value) => Some(value),
        _ => None,
    }
}

fn one<V: Clone>(answer: Answer, values: &[V]) -> Option<V> {
    match answer {
        Answer::One(index) => values.get(index).cloned(),
        _ => None,
    }
}

fn many<V: Clone>(answer: Answer, values: &[V]) -> Option<Vec<V>> {
    match answer {
        Answer::Many(indexes) => indexes
            .into_iter()
            .map(|index| values.get(index).cloned())
            .collect(),
        _ => None,
    }
}

type Validate<'a, T> = Box<dyn Fn(&T) -> std::result::Result<(), String> + Send + Sync + 'a>;
type Filter<'a, T> = Box<dyn Fn(T) -> T + Send + Sync + 'a>;
type Transformer<'a, T> = Box<dyn Fn(&T) -> String + Send + Sync + 'a>;

/// A question and its options. `V` is the type of the values of its choices.
struct Question<'a, T, V = ()> {
    message: String,
    kind: Kind,
    values: Vec<V>,
    convert: Convert<T, V>,
    default: Option<Answer>,
    validate: Option<Validate<'a, T>>,
    filter: Option<Filter<'a, T>>,
    transformer: Option<Transformer<'a, T>>,
    when: bool,
    prefix: String,
    suffix: String,
}

impl<T, V> Debug for Question<'_, T, V> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Question")
            .field("message", &self.message)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl<'a, T: 'static, V> Question<'a, T, V> {
    fn new(message: impl Into<String>, kind: Kind, values: Vec<V>, convert: Convert<T, V>) -> Self {
        Self {
            message: message.into(),
            kind,
            values,
            convert,
            default: None,
            validate: None,
            filter: None,
            transformer: None,
            when: true,
            prefix: "?".to_string(),
            suffix: String::new(),
        }
    }

    /// The question as the terminal shows it, with its colors.
    fn shown(&self) -> String {
        Color::apply(&format!("{}{}", self.message, self.suffix))
    }

    /// The question without colors, as errors and the fake name it.
    fn plain(&self) -> String {
        Color::remove_colors(&Color::apply(&self.message))
    }

    async fn ask(self) -> Result<T> {
        if !self.when {
            let answer = self
                .default
                .clone()
                .or_else(|| self.empty())
                .ok_or_else(|| self.unanswered())?;

            return self.value(answer);
        }

        #[cfg(feature = "testing")]
        if fake::active() {
            return self.in_fake();
        }

        if std::io::stdin().is_terminal() {
            self.in_terminal().await
        } else {
            self.in_input().await
        }
    }

    /// The answer of a question that `when(false)` skips, without a default. A list has
    /// none.
    fn empty(&self) -> Option<Answer> {
        match self.kind {
            Kind::Input | Kind::Secret { .. } | Kind::Editor { .. } => {
                Some(Answer::Text(String::new()))
            }
            Kind::Confirm => Some(Answer::Bool(false)),
            Kind::List { .. } => None,
            Kind::Checkbox { .. } => Some(Answer::Many(Vec::new())),
        }
    }

    /// The value of an answer.
    fn value(&self, answer: Answer) -> Result<T> {
        (self.convert)(answer, &self.values)
            .ok_or_else(|| self.failure("the answer does not fit the question"))
    }

    /// Run the filter, then the validation, as inquirer does.
    fn check(&self, value: T) -> std::result::Result<T, String> {
        let value = match &self.filter {
            Some(filter) => filter(value),
            None => value,
        };

        match &self.validate {
            Some(validate) => validate(&value).map(|()| value),
            None => Ok(value),
        }
    }

    async fn in_terminal(&self) -> Result<T> {
        let mut problem = None;
        let mut typed = None;

        loop {
            let setup = terminal::Setup {
                message: self.shown(),
                prefix: self.prefix.clone(),
                kind: self.kind.clone(),
                default: self.default.clone(),
                problem: problem.take(),
                typed: typed.take(),
                colored: Color::enabled(),
            };
            let answer = on_thread(move || setup.ask())
                .await
                .map_err(|error| self.failure(error))?
                .map_err(|error| self.refused(error))?;
            let answer = match (&self.kind, answer) {
                (Kind::Secret { .. }, Answer::Text(text)) if text.is_empty() => {
                    self.default.clone().unwrap_or(Answer::Text(text))
                }
                (_, answer) => answer,
            };

            if matches!(self.kind, Kind::Input | Kind::Editor { .. }) {
                typed = answer.text().map(str::to_string);
            }

            match self.check(self.value(answer)?) {
                Ok(value) => {
                    if let Some(transformer) = &self.transformer {
                        let line = self.answered(&transformer(&value));

                        let _ = writeln!(std::io::stderr().lock(), "{ERASE_ANSWER}{line}");
                    }

                    return Ok(value);
                }
                Err(message) => {
                    let _ = write!(std::io::stderr().lock(), "{ERASE_ANSWER}");

                    problem = Some(message);
                }
            }
        }
    }

    /// Read the answer from the standard input, a line for each question.
    async fn in_input(&self) -> Result<T> {
        loop {
            let line = on_thread(read_line)
                .await
                .map_err(|error| self.failure(error))?
                .map_err(|error| self.failure(error.to_string()))?;

            let Some(line) = line else {
                let Some(default) = self.default.clone() else {
                    return Err(self.unanswered());
                };

                return self
                    .check(self.value(default)?)
                    .map_err(|message| self.invalid(message));
            };

            let checked = match self.parse(&line) {
                Ok(answer) => self
                    .check(self.value(answer.clone())?)
                    .map(|value| (answer, value)),
                Err(message) => Err(message),
            };

            match checked {
                Ok((answer, value)) => {
                    output::simple(&self.answered(&self.show(&answer, &value)));

                    return Ok(value);
                }
                Err(message) => {
                    output::write(Stream::Stderr, &Color::red().paint(format!(">> {message}")))
                }
            }
        }
    }

    /// The answer of a line of the standard input. An empty line is Enter in a terminal.
    fn parse(&self, line: &str) -> std::result::Result<Answer, String> {
        let not_a_choice = || "The answer is not one of the choices".to_string();
        let empty = line.trim().is_empty();

        if empty && let Some(default) = &self.default {
            return Ok(default.clone());
        }

        Ok(match &self.kind {
            Kind::Input | Kind::Secret { .. } | Kind::Editor { .. } => {
                Answer::Text(line.to_string())
            }
            Kind::Confirm if empty => Answer::Bool(true),
            Kind::Confirm => Answer::Bool(line.trim().to_lowercase().starts_with('y')),
            Kind::List { labels, .. } if empty && labels.is_empty() => Err(not_a_choice())?,
            Kind::List { .. } if empty => Answer::One(0),
            Kind::List { labels, .. } => {
                Answer::One(Label::pick(labels, line.trim()).ok_or_else(not_a_choice)?)
            }
            Kind::Checkbox { checked, .. } if empty => Answer::Many(checked.clone()),
            Kind::Checkbox { labels, .. } => Answer::Many(ordered(
                line.split(',')
                    .map(|part| Label::pick(labels, part.trim()).ok_or_else(not_a_choice))
                    .collect::<std::result::Result<_, _>>()?,
            )),
        })
    }

    /// What the terminal shows after the answer: the choices as they were picked, and the
    /// rest as `filter()` left them.
    fn show(&self, answer: &Answer, value: &T) -> String {
        let any: &dyn Any = value;

        match (&self.kind, answer) {
            (Kind::Secret { .. }, _) => HIDDEN.to_string(),
            (Kind::Confirm, _) => match any.downcast_ref::<bool>() {
                Some(true) => "Yes".to_string(),
                _ => "No".to_string(),
            },
            (Kind::Editor { .. }, _) => "Received".to_string(),
            (Kind::List { labels, .. }, Answer::One(index)) => labels
                .get(*index)
                .map(Label::shown)
                .unwrap_or_default()
                .to_string(),
            (Kind::Checkbox { labels, .. }, Answer::Many(indexes)) => indexes
                .iter()
                .filter_map(|index| labels.get(*index))
                .map(Label::shown)
                .collect::<Vec<_>>()
                .join(", "),
            _ => match &self.transformer {
                Some(transformer) => transformer(value),
                None => text_of(any).unwrap_or_default(),
            },
        }
    }

    /// The line of an answered question.
    fn answered(&self, answer: &str) -> String {
        format!(
            "{} {} {}",
            Color::green().paint(&self.prefix),
            self.shown(),
            Color::cyan().paint(answer)
        )
    }

    #[cfg(feature = "testing")]
    fn in_fake(&self) -> Result<T> {
        let answer = match fake::take(&self.plain()) {
            Some(given) => self
                .fake_answer(given)
                .ok_or_else(|| self.invalid("the fake answer does not fit the question"))?,
            None => self.default.clone().ok_or_else(|| self.unanswered())?,
        };

        self.check(self.value(answer)?)
            .map_err(|message| self.invalid(message))
    }

    /// A fake answer as an answer of the question: a choice is given by its value or name.
    #[cfg(feature = "testing")]
    fn fake_answer(&self, given: fake::Given) -> Option<Answer> {
        match (&self.kind, given) {
            (Kind::Input | Kind::Secret { .. } | Kind::Editor { .. }, fake::Given::Text(text)) => {
                Some(Answer::Text(text))
            }
            (Kind::Confirm, fake::Given::Bool(value)) => Some(Answer::Bool(value)),
            (Kind::List { labels, .. }, fake::Given::Text(text)) => {
                Label::find(labels, &text).map(Answer::One)
            }
            (Kind::Checkbox { labels, .. }, fake::Given::Many(texts)) => texts
                .iter()
                .map(|text| Label::find(labels, text))
                .collect::<Option<_>>()
                .map(|indexes| Answer::Many(ordered(indexes))),
            _ => None,
        }
    }

    fn unanswered(&self) -> Exception {
        ArtisanError::NoAnswer {
            question: self.plain(),
        }
        .into()
    }

    fn invalid(&self, message: impl Into<String>) -> Exception {
        ArtisanError::InvalidAnswer {
            question: self.plain(),
            message: message.into(),
        }
        .into()
    }

    fn failure(&self, cause: impl Into<String>) -> Exception {
        ArtisanError::InquirerPrompt {
            question: self.plain(),
            cause: cause.into(),
        }
        .into()
    }

    fn refused(&self, error: InquireError) -> Exception {
        match error {
            InquireError::OperationCanceled | InquireError::OperationInterrupted => {
                ArtisanError::PromptCancelled {
                    question: self.plain(),
                }
                .into()
            }
            error => self.failure(error.to_string()),
        }
    }
}

/// Run `work` on a thread of its own, and wait for it without stopping the task. A plain
/// thread, and not one of the runtime: a question that nobody waits for anymore, as after a
/// timeout, must not keep the program from ending.
async fn on_thread<R: Send + 'static>(
    work: impl FnOnce() -> R + Send + 'static,
) -> std::result::Result<R, String> {
    let (sender, receiver) = tokio::sync::oneshot::channel();

    std::thread::Builder::new()
        .name("athenna-prompt".to_string())
        .spawn(move || {
            let _ = sender.send(work());
        })
        .map_err(|error| error.to_string())?;

    receiver.await.map_err(|error| error.to_string())
}

/// Erase the line of the answer that inquire wrote, to write it again.
const ERASE_ANSWER: &str = "\u{1b}[1A\u{1b}[2K\u{1b}[G";

/// One line of the standard input, without its end. `None` when the input ended.
fn read_line() -> std::io::Result<Option<String>> {
    let mut line = String::new();
    let read = std::io::stdin()
        .lock()
        .take(LONGEST_ANSWER)
        .read_line(&mut line)?;

    if read == 0 {
        return Ok(None);
    }

    if !line.ends_with('\n') && read as u64 == LONGEST_ANSWER {
        return Err(std::io::Error::other("the answer is longer than 1 MiB"));
    }

    if line.ends_with('\n') {
        line.pop();

        if line.ends_with('\r') {
            line.pop();
        }
    }

    Ok(Some(line))
}

macro_rules! question {
    ($question:ident [$($generic:ident),*], $value:ty, $output:ty, $map:expr, $call:literal, $argument:ty, $what:literal) => {
        impl<'a, $($generic: Clone + Send + Sync + 'static),*> $question<'a, $($generic),*> {
            /// Refuse an answer with a message, and ask again. It runs after `filter()`.
            ///
            /// # Examples
            ///
            /// ```
            /// # use athenna_artisan::CommandPrompt;
            /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
            #[doc = concat!("let answer = prompt\n    .", $call, "\n    .validate(|answer| match ", $what, " {\n        true => Ok(()),\n        false => Err(\"Answer it again\"),\n    })\n    .await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn validate<E: Display>(
                mut self,
                validate: impl Fn(&$argument) -> std::result::Result<(), E> + Send + Sync + 'a,
            ) -> Self {
                self.0.validate = Some(Box::new(move |value: &$value| {
                    validate(<$value as Borrow<$argument>>::borrow(value)).map_err(|error| error.to_string())
                }));
                self
            }

            /// Change the answer before `validate()` and before it is given back.
            ///
            /// # Examples
            ///
            /// ```
            /// # use athenna_artisan::CommandPrompt;
            /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
            #[doc = concat!("let answer = prompt.", $call, ".filter(|answer| answer).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn filter(mut self, filter: impl Fn($value) -> $value + Send + Sync + 'a) -> Self {
                self.0.filter = Some(Box::new(filter));
                self
            }

            /// Ask only when `ask` is true. Otherwise the answer is the default, or an empty
            /// one: `""`, `false` or no choices. A `list()` without a default fails with
            /// `E_NO_ANSWER`.
            ///
            /// # Examples
            ///
            /// ```
            /// # use athenna_artisan::CommandPrompt;
            /// # async fn ask(prompt: &CommandPrompt, interactive: bool) -> athenna_common::Result<()> {
            #[doc = concat!("let answer = prompt.", $call, ".when(interactive).await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn when(mut self, ask: bool) -> Self {
                self.0.when = ask;
                self
            }

            /// The text before the question, `?` by default.
            ///
            /// # Examples
            ///
            /// ```
            /// # use athenna_artisan::CommandPrompt;
            /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
            #[doc = concat!("let answer = prompt.", $call, ".prefix(\"❯\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
                self.0.prefix = prefix.into();
                self
            }

            /// A text after the question.
            ///
            /// # Examples
            ///
            /// ```
            /// # use athenna_artisan::CommandPrompt;
            /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
            #[doc = concat!("let answer = prompt.", $call, ".suffix(\" (required)\").await?;")]
            /// # Ok(())
            /// # }
            /// ```
            pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
                self.0.suffix = suffix.into();
                self
            }
        }

        impl<'a, $($generic: Clone + Send + Sync + 'static),*> IntoFuture for $question<'a, $($generic),*> {
            type Output = Result<$output>;
            type IntoFuture = Pin<Box<dyn Future<Output = Result<$output>> + Send + 'a>>;

            fn into_future(self) -> Self::IntoFuture {
                Box::pin(async move { self.0.ask().await.map($map) })
            }
        }
    };
}

/// A question of `self.prompt.input()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let name = prompt.input("What is your name?").default("Ana").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct InputQuestion<'a>(Question<'a, String>);

question!(
    InputQuestion [],
    String,
    String,
    std::convert::identity,
    "input(\"What is your name?\")",
    str,
    "answer.len() >= 2"
);

impl<'a> InputQuestion<'a> {
    /// The answer when the user only presses Enter.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let name = prompt.input("What is your name?").default("Ana").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default(mut self, default: impl Into<String>) -> Self {
        self.0.default = Some(Answer::Text(default.into()));
        self
    }

    /// How the answer is shown after it was given.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let name = prompt
    ///     .input("What is your name?")
    ///     .transformer(|name| name.to_uppercase())
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn transformer(mut self, transformer: impl Fn(&str) -> String + Send + Sync + 'a) -> Self {
        self.0.transformer = Some(Box::new(move |value: &String| transformer(value)));
        self
    }
}

/// A question of `self.prompt.secret()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let password = prompt.secret("What is your password?").mask('•').await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct SecretQuestion<'a>(Question<'a, String>);

question!(
    SecretQuestion [],
    String,
    Secret<String>,
    Secret::new,
    "secret(\"What is your password?\")",
    str,
    "answer.len() >= 12"
);

impl SecretQuestion<'_> {
    /// The answer when the user only presses Enter.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt, saved: String) -> athenna_common::Result<()> {
    /// let token = prompt.secret("What is the token?").default(saved).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default(mut self, default: impl Into<String>) -> Self {
        self.0.default = Some(Answer::Text(default.into()));
        self
    }

    /// The character shown for each one typed, `*` by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let password = prompt.secret("What is your password?").mask('•').await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn mask(mut self, mask: char) -> Self {
        self.0.kind = Kind::Secret { mask };
        self
    }
}

/// A question of `self.prompt.confirm()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let robot = prompt.confirm("Are you a robot?").default(false).await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct ConfirmQuestion<'a>(Question<'a, bool>);

question!(
    ConfirmQuestion [],
    bool,
    bool,
    std::convert::identity,
    "confirm(\"Are you sure?\")",
    bool,
    "*answer"
);

impl ConfirmQuestion<'_> {
    /// The answer when the user only presses Enter: yes, unless `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let robot = prompt.confirm("Are you a robot?").default(false).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default(mut self, default: bool) -> Self {
        self.0.default = Some(Answer::Bool(default));
        self
    }
}

/// A question of `self.prompt.editor()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let code = prompt.editor("Write a hello world").default("fn main() {}").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct EditorQuestion<'a>(Question<'a, String>);

question!(
    EditorQuestion [],
    String,
    String,
    std::convert::identity,
    "editor(\"Write a hello world\")",
    str,
    "!answer.is_empty()"
);

impl EditorQuestion<'_> {
    /// The text that the editor starts with.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let code = prompt.editor("Write a hello world").default("fn main() {}").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default(mut self, default: impl Into<String>) -> Self {
        self.0.default = Some(Answer::Text(default.into()));
        self
    }

    /// The extension of the file that the editor opens, `.txt` by default, so the editor
    /// colors its code.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let code = prompt.editor("Write a hello world").postfix(".rs").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn postfix(mut self, postfix: impl Into<String>) -> Self {
        self.0.kind = Kind::Editor {
            postfix: postfix.into(),
        };
        self
    }
}

/// A question of `self.prompt.list()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let card = prompt.list("Select your card", ["debit", "credit"]).default("credit").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct ListQuestion<'a, V = String>(Question<'a, V, V>);

question!(
    ListQuestion[V],
    V,
    V,
    std::convert::identity,
    "list(\"Select your card\", [\"debit\", \"credit\"])",
    V,
    "answer != \"credit\""
);

impl<V: Clone + Send + Sync + 'static> ListQuestion<'_, V> {
    /// How many choices are shown at once, 7 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let card = prompt.list("Select your card", ["debit", "credit"]).page_size(10).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn page_size(mut self, size: usize) -> Self {
        if let Kind::List { page_size, .. } = &mut self.0.kind {
            *page_size = size.max(1);
        }
        self
    }
}

impl<V: Clone + Send + Sync + 'static> ListQuestion<'_, V> {
    /// The choice that starts selected, by its value. A value that is not a choice is left
    /// out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let card = prompt.list("Select your card", ["debit", "credit"]).default("credit").await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default<D>(mut self, default: D) -> Self
    where
        V: PartialEq<D>,
    {
        self.0.default = self
            .0
            .values
            .iter()
            .position(|value| *value == default)
            .map(Answer::One);
        self
    }
}

/// A question of `self.prompt.checkbox()`, asked by `.await`.
///
/// # Examples
///
/// ```
/// # use athenna_artisan::CommandPrompt;
/// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
/// let roles = prompt.checkbox("Select the roles", ["customer", "admin"]).default(["admin"]).await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
#[must_use = "a question is asked by `.await`"]
pub struct CheckboxQuestion<'a, V = String>(Question<'a, Vec<V>, V>);

question!(
    CheckboxQuestion[V],
    Vec<V>,
    Vec<V>,
    std::convert::identity,
    "checkbox(\"Select the roles\", [\"customer\", \"admin\"])",
    [V],
    "!answer.is_empty()"
);

impl<V: Clone + Send + Sync + 'static> CheckboxQuestion<'_, V> {
    /// How many choices are shown at once, 7 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let roles = prompt.checkbox("Select the roles", ["customer", "admin"]).page_size(10).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn page_size(mut self, size: usize) -> Self {
        if let Kind::Checkbox { page_size, .. } = &mut self.0.kind {
            *page_size = size.max(1);
        }
        self
    }
}

impl<V: Clone + Send + Sync + 'static> CheckboxQuestion<'_, V> {
    /// The choices that start selected, by their values. The choices with `Choice::checked()`
    /// stay selected too. A value that is not a choice is left out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_artisan::CommandPrompt;
    /// # async fn ask(prompt: &CommandPrompt) -> athenna_common::Result<()> {
    /// let roles = prompt.checkbox("Select the roles", ["customer", "admin"]).default(["admin"]).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn default<D>(mut self, default: impl IntoIterator<Item = D>) -> Self
    where
        V: PartialEq<D>,
    {
        let Kind::Checkbox { checked, .. } = &self.0.kind else {
            return self;
        };
        let mut indexes = checked.clone();

        for wanted in default {
            indexes.extend(self.0.values.iter().position(|value| *value == wanted));
        }

        self.0.default = Some(Answer::Many(ordered(indexes)));
        self
    }
}
