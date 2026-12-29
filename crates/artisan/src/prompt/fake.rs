//! The answers of a test, for `self.prompt`.

use std::sync::{Mutex, PoisonError};

use athenna_common::Color;

use super::CommandPrompt;

/// An answer that a test gives, before it meets its question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Given {
    Text(String),
    Bool(bool),
    Many(Vec<String>),
}

/// The answers that are left and the questions asked, while the fake is on.
#[derive(Debug, Default)]
struct State {
    answers: Vec<(String, Given)>,
    asked: Vec<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Whether a test turned the fake on.
pub(super) fn active() -> bool {
    STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some()
}

/// Keep that the question was asked, and give its first answer that is left.
pub(super) fn take(question: &str) -> Option<Given> {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let state = state.as_mut()?;
    let index = state
        .answers
        .iter()
        .position(|(asked, _)| asked == question);

    state.asked.push(question.to_string());

    index.map(|index| state.answers.remove(index).1)
}

/// What a fake gives to a question: a text, a `bool` or many texts. A choice is given by its
/// name, or by its value when the value is a text or a number.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::{CommandPrompt, FakeAnswer};
///
/// let answer: FakeAnswer = "Ana".into();
/// let prompt = CommandPrompt::fake().answer("What is your name?", answer);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeAnswer(Given);

impl From<&str> for FakeAnswer {
    fn from(text: &str) -> Self {
        Self(Given::Text(text.to_string()))
    }
}

impl From<String> for FakeAnswer {
    fn from(text: String) -> Self {
        Self(Given::Text(text))
    }
}

impl From<bool> for FakeAnswer {
    fn from(value: bool) -> Self {
        Self(Given::Bool(value))
    }
}

impl<const N: usize> From<[&str; N]> for FakeAnswer {
    fn from(values: [&str; N]) -> Self {
        Self(Given::Many(
            values.iter().map(ToString::to_string).collect(),
        ))
    }
}

impl From<Vec<&str>> for FakeAnswer {
    fn from(values: Vec<&str>) -> Self {
        Self(Given::Many(
            values.iter().map(ToString::to_string).collect(),
        ))
    }
}

impl From<Vec<String>> for FakeAnswer {
    fn from(values: Vec<String>) -> Self {
        Self(Given::Many(values))
    }
}

/// The answers of a test, from [`CommandPrompt::fake()`]. No question reaches the terminal
/// or the standard input while it is on.
///
/// Each answer goes to its question once, in the order they were given, so a question asked
/// twice takes two answers. A question without an answer takes its `.default()`, or fails
/// with `E_NO_ANSWER`. `validate()` and `filter()` run on the answers, and an answer that
/// `validate()` refuses fails with `E_INVALID_ANSWER`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_artisan::CommandPrompt;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> athenna_common::Result<()> {
/// let prompt = CommandPrompt::fake()
///     .answer("What is your name?", "Ana")
///     .answer("Add another property?", true)
///     .answer("Add another property?", false);
///
/// # let shared = &athenna_artisan::Context::shared().prompt;
/// # let _ = shared.input("What is your name?").await?;
/// prompt.assert_asked("What is your name?");
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
#[must_use = "the fake gives answers and checks the questions"]
pub struct PromptFake(());

impl CommandPrompt {
    /// Answer the questions of `self.prompt` in a test, without a terminal. It is on for
    /// the whole process, as `cargo nextest` runs each test in a process of its own.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandPrompt;
    ///
    /// let prompt = CommandPrompt::fake().answer("Select the roles", ["admin"]);
    /// ```
    pub fn fake() -> PromptFake {
        *STATE.lock().unwrap_or_else(PoisonError::into_inner) = Some(State::default());

        PromptFake(())
    }
}

impl PromptFake {
    /// Give `answer` to the next time that `question` is asked. The question is its text
    /// without colors: `"Add the ({yellow} id)?"` is answered by `"Add the id?"`.
    ///
    /// A choice of `list()` or `checkbox()` is given by its name, or by its value when the
    /// value is a text or a number.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandPrompt;
    ///
    /// let prompt = CommandPrompt::fake()
    ///     .answer("What is your name?", "Ana")
    ///     .answer("Are you a robot?", false)
    ///     .answer("Select the roles", ["customer", "admin"]);
    /// ```
    pub fn answer(self, question: impl AsRef<str>, answer: impl Into<FakeAnswer>) -> Self {
        let question = Color::remove_colors(&Color::apply(question.as_ref()));
        let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);

        state
            .get_or_insert_with(State::default)
            .answers
            .push((question, answer.into().0));

        self
    }

    /// Fail the test when `question` was not asked.
    ///
    /// # Panics
    ///
    /// When the question was not asked.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandPrompt;
    ///
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> athenna_common::Result<()> {
    /// let prompt = CommandPrompt::fake().answer("What is your name?", "Ana");
    ///
    /// # let _ = athenna_artisan::Context::shared().prompt.input("What is your name?").await?;
    /// prompt.assert_asked("What is your name?");
    /// # Ok(())
    /// # }
    /// ```
    #[track_caller]
    pub fn assert_asked(&self, question: &str) {
        let asked = Self::asked();

        assert!(
            asked.iter().any(|asked| asked == question),
            "expected the question {question:?} to be asked. The questions asked: {asked:?}"
        );
    }

    /// Fail the test when `question` was asked.
    ///
    /// # Panics
    ///
    /// When the question was asked.
    ///
    /// # Examples
    ///
    /// ```rust standalone_crate
    /// use athenna_artisan::CommandPrompt;
    ///
    /// let prompt = CommandPrompt::fake();
    ///
    /// prompt.assert_not_asked("Delete everything?");
    /// ```
    #[track_caller]
    pub fn assert_not_asked(&self, question: &str) {
        let asked = Self::asked();

        assert!(
            !asked.iter().any(|asked| asked == question),
            "expected the question {question:?} not to be asked"
        );
    }

    fn asked() -> Vec<String> {
        STATE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|state| state.asked.clone())
            .unwrap_or_default()
    }
}
