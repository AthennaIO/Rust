//! The text of the helpers of `self.logger`, as the Node.js version writes it.

use athenna_artisan::Context;
use athenna_common::Color;
use pretty_assertions::assert_eq;
use serde_json::json;

fn logger() -> &'static athenna_artisan::CommandLogger {
    Color::set_enabled(false);

    &Context::shared().logger
}

#[test]
fn writes_a_table() {
    let table = logger()
        .table()
        .head(["Package", "Version"])
        .row(["@athenna/common", "5.0.0"])
        .row(["@athenna/http", "5.1.0"]);

    assert_eq!(
        table.to_string(),
        "\
┌─────────────────┬─────────┐
│ Package         │ Version │
├─────────────────┼─────────┤
│ @athenna/common │ 5.0.0   │
├─────────────────┼─────────┤
│ @athenna/http   │ 5.1.0   │
└─────────────────┴─────────┘"
    );
}

#[test]
fn writes_a_sticker() {
    let sticker = logger()
        .sticker()
        .head("Athenna")
        .add("First line")
        .add("")
        .add("Second");

    assert_eq!(
        sticker.to_string(),
        "\
╭────────────────────╮
│     Athenna        │
├────────────────────┤
│                    │
│     First line     │
│                    │
│     Second         │
│                    │
╰────────────────────╯"
    );
    assert_eq!(
        logger().sticker().add("Only a row").to_string(),
        "\
╭────────────────────╮
│                    │
│     Only a row     │
│                    │
╰────────────────────╯"
    );
}

#[test]
fn writes_an_instruction() {
    let instruction = logger()
        .instruction()
        .head("Next steps")
        .add("cd app")
        .add("npm run dev");

    assert_eq!(
        instruction.to_string(),
        "\
╭───────────────────────╮
│     Next steps        │
├───────────────────────┤
│                       │
│     ❯ cd app          │
│     ❯ npm run dev     │
│                       │
╰───────────────────────╯"
    );
}

#[test]
fn writes_columns() {
    let column = |data| logger().column(data).to_string();

    assert_eq!(
        column(
            json!({ "make:command <name>": "Make a new command file.", "list <alias>": "List." })
        ),
        "\
KEY                 VALUE
make:command <name> Make a new command file.
list <alias>        List."
    );
    assert_eq!(
        logger()
            .column(json!({ "a": "b" }))
            .columns(["COMMAND", "DESCRIPTION"])
            .to_string(),
        "COMMAND DESCRIPTION\na       b"
    );
    assert_eq!(
        column(json!([{ "name": "Ana", "age": 3 }, { "name": "Lima", "age": 40 }])),
        "NAME AGE\nAna  3\nLima 40"
    );
}

#[test]
fn a_table_takes_the_width_of_the_text_without_its_colors() {
    Color::set_enabled(true);

    let table = Context::shared()
        .logger
        .table()
        .row([Color::yellow().paint("Ana"), "❯ é".to_string()]);

    assert_eq!(
        Color::remove_colors(&table.to_string()),
        "\
┌─────┬─────┐
│ Ana │ ❯ é │
└─────┴─────┘"
    );
}
