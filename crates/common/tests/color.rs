//! Tests of `Color`. Each test runs in its own process, so turning the colors on here
//! does not change another test.

use athenna_common::prelude::*;

#[test]
fn styles_are_chained() {
    Color::set_enabled(true);

    assert_eq!(Color::yellow().paint("a"), "\u{1b}[33ma\u{1b}[39m");
    assert_eq!(
        Color::yellow().bold().paint("a"),
        "\u{1b}[1m\u{1b}[33ma\u{1b}[39m\u{1b}[22m"
    );
    assert_eq!(Color::gray().paint(1), "\u{1b}[90m1\u{1b}[39m");
    assert_eq!(Color::style().bg_red().paint("a"), "\u{1b}[41ma\u{1b}[49m");
    assert_eq!(
        Color::purple().paint("a"),
        "\u{1b}[38;2;118;40;200ma\u{1b}[39m"
    );
    assert_eq!(
        Color::style().bg_hex("#f18b0e").paint("a"),
        "\u{1b}[48;2;241;139;14ma\u{1b}[49m"
    );
    assert_eq!(
        Color::style().hex("#fff").paint("a"),
        "\u{1b}[38;2;255;255;255ma\u{1b}[39m"
    );
    assert_eq!(Color::style().hex("nope").paint("a"), "a");
}

#[test]
fn an_inner_color_does_not_end_the_outer_one() {
    Color::set_enabled(true);

    let inner = Color::red().paint("b");
    let outer = Color::yellow().paint(format!("a{inner}c"));

    // After the red ends, the yellow starts again for `c`.
    assert_eq!(
        outer,
        "\u{1b}[33ma\u{1b}[31mb\u{1b}[39m\u{1b}[33mc\u{1b}[39m"
    );
}

#[test]
fn colors_can_be_off() {
    Color::set_enabled(false);

    assert!(!Color::enabled());
    assert_eq!(Color::yellow().bold().paint("a"), "a");
    assert_eq!(Color::http_method("GET"), " GET ");
    assert_eq!(Color::status_code(500), " 500 ");
}

#[test]
fn colors_are_removed() {
    assert_eq!(
        Color::remove_colors("\u{1b}[1m\u{1b}[33mDone\u{1b}[39m\u{1b}[22m!"),
        "Done!"
    );
    assert_eq!(Color::remove("\u{1b}[38;2;118;40;200ma\u{1b}[39m"), "a");
    assert_eq!(Color::remove_colors("\u{1b}[2K\u{1b}[1Gline"), "line");
    assert_eq!(Color::remove_colors("no colors, [33m"), "no colors, [33m");
}

#[test]
fn templates_are_painted() {
    Color::set_enabled(true);

    assert_eq!(
        Color::apply("Run ({yellow,bold} cargo test) now"),
        format!("Run {} now", Color::yellow().bold().paint("cargo test"))
    );
    assert_eq!(
        Color::apply("({bgRed} a) ({bg_red} b)"),
        format!(
            "{} {}",
            Color::style().bg_red().paint("a"),
            Color::style().bg_red().paint("b")
        )
    );
    assert_eq!(Color::apply("({unknown} a)"), "a");
    assert_eq!(Color::apply("({yellow}no space)"), "({yellow}no space)");
    assert_eq!(Color::apply("({yellow} not closed"), "({yellow} not closed");
}

#[test]
fn methods_and_statuses_have_their_colors() {
    Color::set_enabled(true);

    assert_eq!(
        Color::method_style("get"),
        Color::style().bg_purple().bold()
    );
    assert_eq!(
        Color::method_style("DELETE"),
        Color::style().bg_red().bold()
    );
    assert_eq!(
        Color::method_style("TRACE"),
        Color::style().bg_gray().bold()
    );
    assert_eq!(
        Color::status_code(201),
        Color::style().bg_green().bold().paint(" 201 ")
    );
    assert_eq!(
        Color::status_code(302),
        Color::style().bg_cyan().bold().paint(" 302 ")
    );
    assert_eq!(
        Color::status_code(404),
        Color::style().bg_orange().bold().paint(" 404 ")
    );
    assert_eq!(
        Color::status_code(503),
        Color::style().bg_red().bold().paint(" 503 ")
    );
    assert_eq!(Color::fatal(), Color::style().bg_red());
}
