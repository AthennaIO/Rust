use athenna_common::{Color, Style};

use crate::output;

/// Lines that say what happened to something, as `CREATE: src/user.rs`, from
/// `self.logger.action("create")`.
///
/// The texts after the labels stay in one column.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
///
/// // In a command, it is `self.logger`.
/// fn report(logger: &CommandLogger) {
///     let action = logger.action("create");
///
///     action.succeeded("src/models/user.rs");
///     action.reason("it already exists").skipped("src/models/post.rs");
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Action {
    name: String,
    reason: Option<String>,
}

impl Action {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            reason: None,
        }
    }

    /// The same action with a reason, written after the text of `skipped()` or `failed()`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn skip(logger: &CommandLogger) {
    ///     logger.action("create").reason("it already exists").skipped("src/models/user.rs");
    /// }
    /// ```
    #[must_use]
    pub fn reason(&self, reason: impl Into<String>) -> Self {
        Self {
            name: self.name.clone(),
            reason: Some(reason.into()),
        }
    }

    /// Write the action in green, as `CREATE: src/models/user.rs`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn created(logger: &CommandLogger) {
    ///     logger.action("create").succeeded("src/models/user.rs");
    /// }
    /// ```
    pub fn succeeded(&self, text: impl AsRef<str>) {
        let label = self.name.to_uppercase();

        output::simple(&self.line(&label, Color::green().bold(), text.as_ref(), None));
    }

    /// Write `SKIP:` in cyan, with the reason, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn skipped(logger: &CommandLogger) {
    ///     logger.action("create").skipped("src/models/user.rs");
    /// }
    /// ```
    pub fn skipped(&self, text: impl AsRef<str>) {
        let reason = self.reason.as_deref();

        output::simple(&self.line("SKIP", Color::cyan().bold(), text.as_ref(), reason));
    }

    /// Write `ERROR:` in red, with the reason, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn failed(logger: &CommandLogger) {
    ///     logger.action("create").reason("no permission").failed("src/models/user.rs");
    /// }
    /// ```
    pub fn failed(&self, text: impl AsRef<str>) {
        let reason = self.reason.as_deref();

        output::simple(&self.line("ERROR", Color::red().bold(), text.as_ref(), reason));
    }

    pub(crate) fn line(
        &self,
        label: &str,
        style: Style,
        text: &str,
        reason: Option<&str>,
    ) -> String {
        let longest = self.name.chars().count().max("ERROR".len());
        let spaces = " ".repeat(1 + longest.saturating_sub(label.chars().count()));
        let mut line = format!("{}{spaces}{text}", style.paint(format!("{label}:")));

        if let Some(reason) = reason {
            line.push_str(&Color::dim().paint(format!(" ({reason})")));
        }

        line
    }
}
