//! The help of the program and of each command.

use athenna_common::Color;

use crate::spec::{Field, Registration, Shape, Spec};

/// The help of the program, with every command.
pub(crate) fn program(commands: &[&'static Registration], program: &str) -> String {
    let mut rows: Vec<(String, String)> = commands
        .iter()
        .map(|registration| {
            (
                signature(registration.spec),
                registration.spec.description.to_string(),
            )
        })
        .collect();

    rows.push((
        "help [command]".to_string(),
        "Display help for [command]".to_string(),
    ));
    rows.sort_by(|one, other| one.0.cmp(&other.0));

    let options = vec![
        ("--env <env>".to_string(), ENV.to_string()),
        (
            "-v, --version".to_string(),
            "Output the application version.".to_string(),
        ),
        ("-h, --help".to_string(), HELP.to_string()),
    ];
    let width = rows
        .iter()
        .chain(&options)
        .map(|(term, _)| term.chars().count())
        .max()
        .unwrap_or_default();
    let mut output = String::new();

    section(
        &mut output,
        "Usage:",
        &[format!("  {program} [command] [arguments] [options]")],
    );
    section(
        &mut output,
        "Available Commands:",
        &table(&rows, width, true),
    );
    section(&mut output, "Options:", &table(&options, width, false));

    output
}

/// The help of one command.
pub(crate) fn command(spec: &Spec, program: &str) -> String {
    let arguments: Vec<(String, String)> = spec
        .arguments
        .iter()
        .map(|field| (field.name.to_string(), details(field)))
        .collect();
    let options: Vec<(String, String)> = spec
        .options
        .iter()
        .map(|field| (option(field), details(field)))
        .collect();
    let globals = vec![
        ("--env <env>".to_string(), ENV.to_string()),
        ("-h, --help".to_string(), HELP.to_string()),
    ];
    let width = arguments
        .iter()
        .chain(&options)
        .chain(&globals)
        .map(|(term, _)| term.chars().count())
        .max()
        .unwrap_or_default();
    let mut output = String::new();

    section(
        &mut output,
        "Usage:",
        &[format!("  {program} {}", usage(spec))],
    );

    if !spec.description.is_empty() {
        section(
            &mut output,
            "Description:",
            &[format!("  {}", spec.description)],
        );
    }

    if !arguments.is_empty() {
        section(&mut output, "Arguments:", &table(&arguments, width, false));
    }

    if !options.is_empty() {
        section(&mut output, "Options:", &table(&options, width, false));
    }

    section(
        &mut output,
        "Global Options:",
        &table(&globals, width, false),
    );

    output
}

/// The name of a command with what it takes, as `greet [options] <name>`.
pub(crate) fn signature(spec: &Spec) -> String {
    let mut signature = spec.name.to_string();

    if !spec.options.is_empty() {
        signature.push_str(" [options]");
    }

    for field in spec.arguments {
        signature.push(' ');
        signature.push_str(&argument(field));
    }

    signature
}

const ENV: &str = "The environment the command should run under.";
const HELP: &str = "Display help for command";

/// The usage of a command, with the required parts in yellow.
fn usage(spec: &Spec) -> String {
    let mut usage = spec.name.to_string();

    if !spec.options.is_empty() {
        usage.push(' ');
        usage.push_str(&Color::yellow().paint("[options]"));
    }

    for field in spec.arguments {
        usage.push(' ');
        usage.push_str(&Color::yellow().paint(argument(field)));
    }

    usage
}

fn argument(field: &Field) -> String {
    match field.shape {
        Shape::Single if field.default.is_none() => format!("<{}>", field.name),
        Shape::Many => format!("[{}...]", field.name),
        _ => format!("[{}]", field.name),
    }
}

fn option(field: &Field) -> String {
    let mut term = match field.short {
        Some(short) => format!("-{short}, --{}", field.name),
        None => format!("--{}", field.name),
    };

    match field.shape {
        Shape::Flag => {}
        Shape::Many => term.push_str(&format!(" <{}...>", field.name)),
        _ => term.push_str(&format!(" <{}>", field.name)),
    }

    term
}

/// The description of a field, with its default and its choices.
fn details(field: &Field) -> String {
    let mut details = field.description.to_string();

    if let Some(default) = field.default {
        let shown = if default.parse::<f64>().is_ok() {
            default.to_string()
        } else {
            format!("{default:?}")
        };

        details.push_str(&format!(" (default: {shown})"));
    }

    let choices = (field.choices)();

    if !choices.is_empty() {
        let choices: Vec<String> = choices.iter().map(|choice| format!("{choice:?}")).collect();

        details.push_str(&format!(" (choices: {})", choices.join(", ")));
    }

    details.trim().to_string()
}

fn table(rows: &[(String, String)], width: usize, bold: bool) -> Vec<String> {
    rows.iter()
        .map(|(term, description)| {
            let padded = format!("{term:width$}");
            let style = if bold {
                Color::green().bold()
            } else {
                Color::green()
            };

            format!("  {}  {description}", style.paint(padded))
                .trim_end()
                .to_string()
        })
        .collect()
}

fn section(output: &mut String, title: &str, lines: &[String]) {
    if !output.is_empty() {
        output.push('\n');
    }

    output.push_str(&Color::yellow().bold().paint(title));
    output.push('\n');

    for line in lines {
        output.push_str(line);
        output.push('\n');
    }
}
