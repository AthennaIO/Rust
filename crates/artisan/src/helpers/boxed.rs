use std::fmt;

use crate::helpers::Table;
use crate::output;

/// A box with round corners: an optional title and the lines added to it.
#[derive(Debug, Clone, Default)]
struct Card {
    head: Option<String>,
    rows: String,
}

impl Card {
    fn head(&mut self, text: String) {
        self.head = Some(format!("    {text}    "));
    }

    fn add(&mut self, row: &str, bullet: &str) {
        if self.rows.is_empty() {
            self.rows.push('\n');
        }

        if row.is_empty() {
            self.rows.push('\n');
            return;
        }

        self.rows.push_str(&format!("    {bullet}{row}    \n"));
    }

    fn table(&self) -> Table {
        let table = Table::new().round();
        let table = match &self.head {
            Some(head) => table.head([head.as_str()]),
            None => table,
        };

        table.row([self.rows.as_str()])
    }
}

/// A box with a title and lines, from `self.logger.sticker()`.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
///
/// // In a command, it is `self.logger`.
/// fn welcome(logger: &CommandLogger) {
///     logger
///         .sticker()
///         .head("Athenna")
///         .add("The server is running.")
///         .add("")
///         .add("http://localhost:3000")
///         .render();
/// }
/// ```
#[derive(Debug, Clone, Default)]
#[must_use = "a sticker writes nothing until `render()`"]
pub struct Sticker(Card);

impl Sticker {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Set the title of the box, written in purple.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn title(logger: &CommandLogger) {
    ///     logger.sticker().head("Done").add("7 files").render();
    /// }
    /// ```
    pub fn head(mut self, text: impl Into<String>) -> Self {
        self.0.head(text.into());
        self
    }

    /// Add a line. An empty text adds an empty line.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn lines(logger: &CommandLogger) {
    ///     logger.sticker().add("First").add("").add("Second").render();
    /// }
    /// ```
    // The name of Node.js: it adds a line, not a value.
    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, row: impl AsRef<str>) -> Self {
        self.0.add(row.as_ref(), "");
        self
    }

    /// Write the box in the terminal, as `self.logger.simple()` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn show(logger: &CommandLogger) {
    ///     logger.sticker().add("Ready").render();
    /// }
    /// ```
    pub fn render(self) {
        output::simple(&self.to_string());
    }
}

/// The box as text, with its colors.
impl fmt::Display for Sticker {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.table().fmt(formatter)
    }
}

/// A box of steps, each one with `❯`, from `self.logger.instruction()`.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
///
/// // In a command, it is `self.logger`.
/// fn next_steps(logger: &CommandLogger) {
///     logger
///         .instruction()
///         .head("Next steps")
///         .add("cd my-app")
///         .add("cargo artisan serve")
///         .render();
/// }
/// ```
#[derive(Debug, Clone, Default)]
#[must_use = "an instruction writes nothing until `render()`"]
pub struct Instruction(Card);

impl Instruction {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Set the title of the box, written in purple.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn title(logger: &CommandLogger) {
    ///     logger.instruction().head("Next steps").add("cd my-app").render();
    /// }
    /// ```
    pub fn head(mut self, text: impl Into<String>) -> Self {
        self.0.head(text.into());
        self
    }

    /// Add a step. An empty text adds an empty line.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn steps(logger: &CommandLogger) {
    ///     logger.instruction().add("cd my-app").add("cargo artisan serve").render();
    /// }
    /// ```
    // The name of Node.js: it adds a line, not a value.
    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, row: impl AsRef<str>) -> Self {
        self.0.add(row.as_ref(), "❯ ");
        self
    }

    /// Write the box in the terminal, as `self.logger.simple()` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn show(logger: &CommandLogger) {
    ///     logger.instruction().add("cargo artisan serve").render();
    /// }
    /// ```
    pub fn render(self) {
        output::simple(&self.to_string());
    }
}

/// The box as text, with its colors.
impl fmt::Display for Instruction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.table().fmt(formatter)
    }
}
