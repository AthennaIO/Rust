use std::fmt;

use serde::Serialize;
use serde_json::Value;

use crate::helpers::table::width;
use crate::output;

/// Values in columns, without borders, from `self.logger.column()`.
///
/// A map gives the columns `KEY` and `VALUE`, and a list of objects one column for each
/// field. `.columns()` changes the titles.
///
/// # Examples
///
/// ```
/// use athenna_artisan::CommandLogger;
/// use serde_json::json;
///
/// // In a command, it is `self.logger`.
/// fn commands(logger: &CommandLogger) {
///     logger
///         .column(json!({ "list <alias>": "List the commands of a group." }))
///         .columns(["COMMAND", "DESCRIPTION"])
///         .render();
/// }
/// ```
#[derive(Debug, Clone)]
#[must_use = "a column writes nothing until `render()`"]
pub struct Column {
    titles: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Column {
    pub(crate) fn new(data: impl Serialize) -> Self {
        let text = |value: &Value| match value {
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };

        match serde_json::to_value(data).unwrap_or(Value::Null) {
            Value::Object(map) => Self {
                titles: vec!["KEY".to_string(), "VALUE".to_string()],
                rows: map
                    .iter()
                    .map(|(key, value)| vec![key.clone(), text(value)])
                    .collect(),
            },
            Value::Array(items) => {
                let mut titles: Vec<String> = Vec::new();

                for item in &items {
                    if let Value::Object(map) = item {
                        for key in map.keys() {
                            if !titles.contains(key) {
                                titles.push(key.clone());
                            }
                        }
                    }
                }

                let rows = items
                    .iter()
                    .map(|item| {
                        titles
                            .iter()
                            .map(|title| item.get(title).map(text).unwrap_or_default())
                            .collect()
                    })
                    .collect();

                Self {
                    titles: titles.iter().map(|title| title.to_uppercase()).collect(),
                    rows,
                }
            }
            _ => Self {
                titles: Vec::new(),
                rows: Vec::new(),
            },
        }
    }

    /// Change the titles of the columns, in their order.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use serde_json::json;
    ///
    /// fn files(logger: &CommandLogger) {
    ///     logger
    ///         .column(json!({ "user.rs": "created" }))
    ///         .columns(["FILE", "STATUS"])
    ///         .render();
    /// }
    /// ```
    pub fn columns<Text: Into<String>>(mut self, titles: impl IntoIterator<Item = Text>) -> Self {
        for (index, title) in titles.into_iter().enumerate() {
            if let Some(old) = self.titles.get_mut(index) {
                *old = title.into();
            }
        }

        self
    }

    /// Write the columns in the terminal, as `self.logger.simple()` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_artisan::CommandLogger;
    /// use serde_json::json;
    ///
    /// fn show(logger: &CommandLogger) {
    ///     logger.column(json!({ "name": "Ana" })).render();
    /// }
    /// ```
    pub fn render(self) {
        output::simple(&self.to_string());
    }
}

/// The columns as text: each one as wide as its longest value, with one space between them.
impl fmt::Display for Column {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let all = std::iter::once(&self.titles).chain(&self.rows);
        let mut widths = vec![0; self.titles.len()];

        for row in all.clone() {
            for (index, value) in row.iter().enumerate() {
                widths[index] = widths[index].max(width(value));
            }
        }

        let lines: Vec<String> = all
            .map(|row| {
                let cells: Vec<String> = row
                    .iter()
                    .enumerate()
                    .map(|(index, value)| {
                        format!("{value}{}", " ".repeat(widths[index] - width(value)))
                    })
                    .collect();

                cells.join(" ").trim_end().to_string()
            })
            .collect();

        formatter.write_str(&lines.join("\n"))
    }
}
