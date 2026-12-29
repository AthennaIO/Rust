use std::fmt;

use athenna_common::Color;
use unicode_width::UnicodeWidthStr;

use crate::output;

/// The lines of a box: the corners change, the rest is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Corners {
    /// `┌ ┐ └ ┘`.
    #[default]
    Square,
    /// `╭ ╮ ╰ ╯`.
    Round,
}

impl Corners {
    fn chars(self) -> [char; 4] {
        match self {
            Self::Square => ['┌', '┐', '└', '┘'],
            Self::Round => ['╭', '╮', '╰', '╯'],
        }
    }
}

/// A table with borders, from `self.logger.table()`.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
///
/// // In a command, it is `self.logger`.
/// fn versions(logger: &CommandLogger) {
///     logger
///         .table()
///         .head(["Package", "Version"])
///         .row(["athenna-http", "0.1.0"])
///         .render();
/// }
/// ```
#[derive(Debug, Clone, Default)]
#[must_use = "a table writes nothing until `render()`"]
pub struct Table {
    head: Vec<String>,
    rows: Vec<Vec<String>>,
    corners: Corners,
}

impl Table {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn round(mut self) -> Self {
        self.corners = Corners::Round;
        self
    }

    /// Set the titles of the columns, written in purple.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn titles(logger: &CommandLogger) {
    ///     logger.table().head(["Name", "Email"]).render();
    /// }
    /// ```
    pub fn head<Text: Into<String>>(mut self, titles: impl IntoIterator<Item = Text>) -> Self {
        self.head = titles
            .into_iter()
            .map(|title| Color::purple().paint(title.into()))
            .collect();
        self
    }

    /// Add a row. A value with `\n` takes more than one line.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn users(logger: &CommandLogger) {
    ///     logger.table().head(["Name"]).row(["Ana"]).row(["Lima"]).render();
    /// }
    /// ```
    pub fn row<Text: Into<String>>(mut self, values: impl IntoIterator<Item = Text>) -> Self {
        self.rows.push(values.into_iter().map(Into::into).collect());
        self
    }

    /// Write the table in the terminal, as `self.logger.simple()` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    ///
    /// fn report(logger: &CommandLogger) {
    ///     logger.table().head(["Done"]).row(["7"]).render();
    /// }
    /// ```
    pub fn render(self) {
        output::simple(&self.to_string());
    }
}

/// The table as text, with its colors, as `toString()` of Node.js.
impl fmt::Display for Table {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rows: Vec<&[String]> = Vec::new();

        if !self.head.is_empty() {
            rows.push(&self.head);
        }

        rows.extend(self.rows.iter().map(Vec::as_slice));

        let columns = rows.iter().map(|row| row.len()).max().unwrap_or(0);
        let mut widths = vec![0; columns];

        for row in &rows {
            for (index, value) in row.iter().enumerate() {
                for line in value.split('\n') {
                    widths[index] = widths[index].max(width(line));
                }
            }
        }

        let [top_left, top_right, bottom_left, bottom_right] = self.corners.chars();
        let border = |left: char, middle: char, right: char| {
            let lines: Vec<String> = widths.iter().map(|width| "─".repeat(width + 2)).collect();

            Color::dim().paint(format!("{left}{}{right}", lines.join(&middle.to_string())))
        };
        let bar = Color::dim().paint("│");
        let mut lines = vec![border(top_left, '┬', top_right)];

        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                lines.push(border('├', '┼', '┤'));
            }

            let cells: Vec<Vec<&str>> = (0..columns)
                .map(|column| {
                    row.get(column)
                        .map_or(vec![""], |value| value.split('\n').collect())
                })
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(1);

            for line in 0..height {
                let mut text = bar.clone();

                for (column, cell) in cells.iter().enumerate() {
                    let value = cell.get(line).copied().unwrap_or("");
                    let pad = widths[column] - width(value);

                    text.push_str(&format!(" {value}{} {bar}", " ".repeat(pad)));
                }

                lines.push(text);
            }
        }

        lines.push(border(bottom_left, '┴', bottom_right));

        formatter.write_str(&lines.join("\n"))
    }
}

/// The columns a text takes in the terminal, without its colors.
pub(crate) fn width(text: &str) -> usize {
    Color::remove_colors(text).width()
}
