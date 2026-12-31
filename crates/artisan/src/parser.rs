//! Reads the arguments of a program into a command and its values.

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction};

use crate::ArtisanError;
use crate::spec::{Input, Name, Registration, Shape, Spec};

/// What the arguments ask for.
pub(crate) enum Parsed {
    /// No command: the help of the program, as an error.
    Nothing,
    /// The help of the program, or of one command.
    Help(Option<&'static Registration>),
    /// The version of the program.
    Version,
    /// Run a command.
    Run {
        registration: &'static Registration,
        input: Input,
        env: Option<String>,
    },
}

/// A mistake in the arguments, and the command it belongs to, when it was found.
pub(crate) struct Mistake {
    pub(crate) error: ArtisanError,
    pub(crate) command: Option<&'static Registration>,
}

/// Read the arguments, without the name of the program.
pub(crate) fn parse(
    commands: &[&'static Registration],
    arguments: &[String],
) -> Result<Parsed, Mistake> {
    let before = arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len());
    let wants_help = arguments[..before]
        .iter()
        .any(|argument| argument == "-h" || argument == "--help");
    let position = command_position(&arguments[..before]);
    // `--version` is of the program wherever it is. `-v` too, unless it comes after the name
    // of a command that has a `-v` of its own, as `route:list -v`.
    let wants_version = |own_v: bool| {
        arguments[..before]
            .iter()
            .enumerate()
            .any(|(index, argument)| match argument.as_str() {
                "--version" => true,
                "-v" => !own_v || position.is_none_or(|position| index < position),
                _ => false,
            })
    };
    let find = |name: &str| {
        commands
            .iter()
            .copied()
            .find(|registration| registration.spec.name == name)
    };

    // Before the name of the command, only the options of the program are accepted, so a
    // value of an option there is never read as the name of a command.
    let head = &arguments[..position.unwrap_or(before)];
    let mut index = 0;

    while index < head.len() {
        let argument = &head[index];

        if argument == "--env" {
            index += 2;
            continue;
        }

        if !is_env(argument) && !["-h", "--help", "-v", "--version"].contains(&argument.as_str()) {
            return Err(Mistake {
                error: unknown_option(argument),
                command: None,
            });
        }

        index += 1;
    }

    let Some(position) = position else {
        if wants_help {
            return Ok(Parsed::Help(None));
        }

        if wants_version(false) {
            return Ok(Parsed::Version);
        }

        return Ok(Parsed::Nothing);
    };

    let name = &arguments[position];
    let own_v = name != "help"
        && find(name).is_some_and(|registration| {
            registration
                .spec
                .options
                .iter()
                .any(|option| option.short == Some('v'))
        });

    if wants_version(own_v) && !wants_help {
        return Ok(Parsed::Version);
    }

    if name == "help" {
        return match arguments.get(position + 1) {
            Some(other) => match find(other) {
                Some(registration) => Ok(Parsed::Help(Some(registration))),
                None => Err(Mistake {
                    error: unknown_command(commands, other),
                    command: None,
                }),
            },
            None => Ok(Parsed::Help(None)),
        };
    }

    let Some(registration) = find(name) else {
        return Err(Mistake {
            error: unknown_command(commands, name),
            command: None,
        });
    };

    if wants_help {
        return Ok(Parsed::Help(Some(registration)));
    }

    let rest: Vec<&String> = arguments
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != position)
        .map(|(_, argument)| argument)
        .collect();
    let mistake = |message: String| Mistake {
        error: ArtisanError::InvalidArguments {
            command: Some(registration.spec.name.to_string()),
            message,
        },
        command: Some(registration),
    };
    let matches = tree(registration.spec)
        .try_get_matches_from(rest)
        .map_err(|error| mistake(message(registration.spec, &error)))?;
    let mut input = Input {
        command: registration.spec.name,
        ..Input::default()
    };

    for (index, field) in registration.spec.arguments.iter().enumerate() {
        if let Some(texts) = texts(&matches, &format!("a{index}")) {
            input.arguments.insert(field.name, texts);
        }
    }

    for (index, field) in registration.spec.options.iter().enumerate() {
        let id = format!("o{index}");

        if field.shape == Shape::Flag {
            if matches.get_flag(&id) {
                input.options.insert(field.name, Vec::new());
            }
        } else if let Some(texts) = texts(&matches, &id) {
            input.options.insert(field.name, texts);
        }
    }

    check(registration.spec, &input).map_err(mistake)?;

    let env = texts(&matches, "env").and_then(|texts| texts.last().cloned());

    Ok(Parsed::Run {
        registration,
        input,
        env,
    })
}

/// The tree of clap for one command. Its help, version and colors are off.
fn tree(spec: &Spec) -> clap::Command {
    let mut command = clap::Command::new(spec.name)
        .no_binary_name(true)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .disable_help_subcommand(true)
        .args_override_self(true)
        .arg(
            Arg::new("env")
                .long("env")
                .value_name("env")
                .action(ArgAction::Set)
                .num_args(1),
        );

    for (index, field) in spec.arguments.iter().enumerate() {
        let required = field.shape == Shape::Single && field.default.is_none();
        let mut argument = Arg::new(format!("a{index}"))
            .value_name(field.name)
            .index(index + 1)
            .required(required)
            .allow_negative_numbers(true);

        argument = match field.shape {
            Shape::Many => argument.action(ArgAction::Append).num_args(1..),
            _ => argument.action(ArgAction::Set).num_args(1),
        };

        command = command.arg(argument);
    }

    for (index, field) in spec.options.iter().enumerate() {
        let mut option = Arg::new(format!("o{index}"))
            .long(field.name)
            .value_name(field.name);

        if let Some(short) = field.short {
            option = option.short(short);
        }

        option = match field.shape {
            Shape::Flag => option.action(ArgAction::SetTrue),
            Shape::Many => option
                .action(ArgAction::Append)
                .num_args(1)
                .allow_negative_numbers(true),
            _ => option
                .action(ArgAction::Set)
                .num_args(1)
                .allow_negative_numbers(true),
        };

        command = command.arg(option);
    }

    command
}

/// Every value typed for an id of clap.
fn texts(matches: &clap::ArgMatches, id: &str) -> Option<Vec<String>> {
    matches
        .try_get_many::<String>(id)
        .ok()
        .flatten()
        .map(|values| values.cloned().collect())
}

/// Check every typed value and every default, before the command or the boot runs.
fn check(spec: &Spec, input: &Input) -> Result<(), String> {
    let fields = spec
        .arguments
        .iter()
        .map(|field| (field, Name::Argument(field.name)))
        .chain(
            spec.options
                .iter()
                .map(|field| (field, Name::Option(field.name))),
        );

    for (field, name) in fields {
        if field.shape == Shape::Flag {
            continue;
        }

        let texts: Vec<&str> = match input.texts(name) {
            Some(texts) => texts.iter().map(String::as_str).collect(),
            None => field.default.into_iter().collect(),
        };

        for text in texts {
            if let Some(problem) = (field.check)(text) {
                return Err(problem.message(name));
            }
        }
    }

    Ok(())
}

/// The position of the name of the command: the first word that is not an option nor the
/// value of `--env`.
fn command_position(arguments: &[String]) -> Option<usize> {
    let mut index = 0;

    while index < arguments.len() {
        let argument = &arguments[index];

        if argument == "--env" {
            index += 2;
            continue;
        }

        if !argument.starts_with('-') {
            return Some(index);
        }

        index += 1;
    }

    None
}

fn is_env(argument: &str) -> bool {
    argument == "--env" || argument.starts_with("--env=")
}

/// The message of a mistake of clap, without any value that was typed.
fn message(spec: &Spec, error: &clap::Error) -> String {
    let argument = || match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(text)) => Some(text.clone()),
        Some(ContextValue::Strings(texts)) => texts.first().cloned(),
        _ => None,
    };
    match error.kind() {
        ErrorKind::UnknownArgument => match argument() {
            Some(text) if text.starts_with('-') => {
                format!("unknown option `{}`", option_name(&text))
            }
            _ => {
                let count = spec.arguments.len();
                let plural = if count == 1 { "" } else { "s" };

                format!(
                    "too many arguments: `{}` takes {count} argument{plural}",
                    spec.name
                )
            }
        },
        ErrorKind::MissingRequiredArgument => {
            let names: Vec<String> = match error.get(ContextKind::InvalidArg) {
                Some(ContextValue::Strings(texts)) => texts.clone(),
                Some(ContextValue::String(text)) => vec![text.clone()],
                _ => Vec::new(),
            };
            let names: Vec<String> = names
                .iter()
                .map(|name| format!("`{}`", name.trim_matches(['<', '>', '[', ']', '.'])))
                .collect();

            format!("missing required argument {}", names.join(", "))
        }
        ErrorKind::InvalidValue
        | ErrorKind::NoEquals
        | ErrorKind::WrongNumberOfValues
        | ErrorKind::TooFewValues => match argument() {
            Some(text) if text.starts_with('-') => {
                format!("the option `{}` needs a value", option_name(&text))
            }
            Some(text) => format!(
                "the argument `{}` needs a value",
                text.trim_matches(['<', '>', '[', ']', '.'])
            ),
            None => "a value is missing".to_string(),
        },
        ErrorKind::InvalidUtf8 => "the arguments must be valid UTF-8".to_string(),
        _ => "the arguments are not valid".to_string(),
    }
}

fn unknown_option(option: &str) -> ArtisanError {
    ArtisanError::InvalidArguments {
        command: None,
        message: format!("unknown option `{}`", option_name(option)),
    }
}

/// The name of an option, without a value glued to it: `--token` of `--token=x`, and `-t`
/// of `-tx`.
fn option_name(text: &str) -> String {
    if text.starts_with("--") {
        return text
            .split([' ', '='])
            .next()
            .unwrap_or_default()
            .to_string();
    }

    text.chars().take(2).collect()
}

/// No command has this name: suggest the closest one.
pub(crate) fn unknown_command(commands: &[&'static Registration], name: &str) -> ArtisanError {
    let suggestion = commands
        .iter()
        .map(|registration| registration.spec.name)
        .chain(["help"])
        .map(|candidate| (distance(name, candidate), candidate))
        .filter(|(distance, candidate)| *distance <= 2.max(candidate.len() / 3))
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate.to_string());

    ArtisanError::UnknownCommand {
        name: name.to_string(),
        suggestion,
    }
}

/// The number of edits from one text to the other.
fn distance(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut previous: Vec<usize> = (0..=other.len()).collect();

    for (row, letter) in one.chars().enumerate() {
        let mut current = vec![row + 1];

        for (column, other_letter) in other.iter().enumerate() {
            let cost = usize::from(letter != *other_letter);
            let value = (previous[column] + cost)
                .min(previous[column + 1] + 1)
                .min(current[column] + 1);

            current.push(value);
        }

        previous = current;
    }

    previous.last().copied().unwrap_or_default()
}
