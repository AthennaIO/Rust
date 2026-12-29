//! A question asked with inquire, on a thread of its own. Only owned values go there; the
//! validation and the filter of the project run on the task, so they may read the fields of
//! the command.

use inquire::error::InquireResult;
use inquire::list_option::ListOption;
use inquire::ui::{Color as Paint, RenderConfig, StyleSheet, Styled};
use inquire::{Confirm, Editor, MultiSelect, Password, PasswordDisplayMode, Select, Text};

use super::{Answer, Kind, Label, ordered};

/// Everything that a question needs on its thread.
pub(super) struct Setup {
    pub(super) message: String,
    pub(super) prefix: String,
    pub(super) kind: Kind,
    pub(super) default: Option<Answer>,
    /// Why the last answer was refused, shown below the question.
    pub(super) problem: Option<String>,
    /// What was typed before the last answer was refused.
    pub(super) typed: Option<String>,
    pub(super) colored: bool,
}

/// An option of a list, shown with its name.
struct Shown(String);

impl std::fmt::Display for Shown {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Setup {
    /// Ask in the terminal, and wait for the answer.
    pub(super) fn ask(&self) -> InquireResult<Answer> {
        self.ask_with(&self.prefix)
    }

    fn ask_with<'a>(&'a self, prefix: &'a str) -> InquireResult<Answer> {
        let paint = |text: &'a str, color: Paint| {
            let styled = Styled::new(text);

            if self.colored {
                styled.with_fg(color)
            } else {
                styled
            }
        };
        let base = match self.colored {
            true => RenderConfig::default(),
            false => RenderConfig::empty(),
        };
        let mut config = RenderConfig {
            prompt_prefix: paint(prefix, Paint::LightGreen),
            answered_prompt_prefix: paint(prefix, Paint::LightGreen),
            ..base
        };

        if self.problem.is_some() && self.colored {
            config.help_message = StyleSheet::new().with_fg(Paint::LightRed);
        }

        if let Kind::Secret { mask } = self.kind {
            config.password_mask = mask;
        }

        let message = self.message.as_str();
        let problem = self.problem.as_deref();

        match &self.kind {
            Kind::Input => {
                let default = self.default.as_ref().and_then(Answer::text);
                let mut prompt = Text::new(message).with_render_config(config);

                if let Some(default) = default {
                    prompt = prompt.with_default(default);
                }

                if let Some(typed) = self.typed.as_deref() {
                    prompt = prompt.with_initial_value(typed);
                }

                if let Some(problem) = problem {
                    prompt = prompt.with_help_message(problem);
                }

                prompt.prompt().map(Answer::Text)
            }
            Kind::Secret { .. } => {
                let mut prompt = Password::new(message)
                    .with_render_config(config)
                    .with_display_mode(PasswordDisplayMode::Masked)
                    .without_confirmation();

                if let Some(problem) = problem {
                    prompt = prompt.with_help_message(problem);
                }

                prompt.prompt().map(Answer::Text)
            }
            Kind::Confirm => {
                let default = match self.default {
                    Some(Answer::Bool(default)) => default,
                    _ => true,
                };
                let mut prompt = Confirm::new(message)
                    .with_render_config(config)
                    .with_default(default);

                if let Some(problem) = problem {
                    prompt = prompt.with_help_message(problem);
                }

                prompt.prompt().map(Answer::Bool)
            }
            Kind::Editor { postfix } => {
                let default = self
                    .typed
                    .as_deref()
                    .or_else(|| self.default.as_ref().and_then(Answer::text));
                let mut prompt = Editor::new(message)
                    .with_render_config(config)
                    .with_file_extension(postfix);

                if let Some(default) = default {
                    prompt = prompt.with_predefined_text(default);
                }

                if let Some(problem) = problem {
                    prompt = prompt.with_help_message(problem);
                }

                prompt.prompt().map(Answer::Text)
            }
            Kind::List { labels, page_size } => {
                let start = match self.default {
                    Some(Answer::One(index)) => index,
                    _ => 0,
                };
                let short = |option: ListOption<&Shown>| labels[option.index].shown().to_string();
                let prompt = Select::new(message, shown(labels))
                    .with_render_config(config)
                    .with_page_size(*page_size)
                    .with_starting_cursor(start)
                    .with_formatter(&short)
                    .without_filtering()
                    .with_help_message(problem.unwrap_or("↑↓ to move, enter to select"));

                prompt.raw_prompt().map(|option| Answer::One(option.index))
            }
            Kind::Checkbox {
                labels,
                page_size,
                checked,
            } => {
                let marked = match &self.default {
                    Some(Answer::Many(indexes)) => indexes,
                    _ => checked,
                };
                let short = |options: &[ListOption<&Shown>]| {
                    options
                        .iter()
                        .map(|option| labels[option.index].shown())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let prompt = MultiSelect::new(message, shown(labels))
                    .with_render_config(config)
                    .with_page_size(*page_size)
                    .with_default(marked)
                    .with_formatter(&short)
                    .without_filtering()
                    .with_help_message(
                        problem.unwrap_or("↑↓ to move, space to select one, → to all, ← to none"),
                    );

                prompt.raw_prompt().map(|options| {
                    Answer::Many(ordered(options.iter().map(|option| option.index).collect()))
                })
            }
        }
    }
}

fn shown(labels: &[Label]) -> Vec<Shown> {
    labels
        .iter()
        .map(|label| Shown(label.name.clone()))
        .collect()
}
