//! Where `self.logger` writes: a channel with the driver of the channel `console` of the
//! configuration, as `Log.standalone()` of Node.js, or the fake of the tests.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

use athenna_common::Color;

use athenna_config::Config;
use athenna_logger::{Channel, Level, Log, Logging, Stream};

/// Write a text in `stdout`, without a level, as `self.logger.simple()`.
pub(crate) fn simple(text: &str) {
    write(Stream::Stdout, text);
}

/// Write a text, one log for each line: the formatter `none` writes a `\n` as `\\n`, so a
/// line of a log never looks like two.
pub(crate) fn write(stream: Stream, text: &str) {
    #[cfg(feature = "testing")]
    if crate::fake::record(stream, text) {
        return;
    }

    let channel = |driver: String| {
        Channel::new(driver)
            .level(Level::Trace)
            .formatter("none")
            .stream(stream)
    };
    // A driver that this build does not have falls back to the terminal.
    let Ok(log) = Log::standalone(channel(driver()))
        .or_else(|_| Log::standalone(channel("console".to_string())))
    else {
        return;
    };

    for line in text.split('\n') {
        log.success(line);
    }
}

/// Whether a spinner may draw its frames: a terminal, a console that is not `null` and no
/// fake.
pub(crate) fn live(stream: Stream) -> bool {
    #[cfg(feature = "testing")]
    if crate::fake::active() {
        return false;
    }

    let terminal = match stream {
        Stream::Stdout => std::io::stdout().is_terminal(),
        Stream::Stderr => std::io::stderr().is_terminal(),
    };

    terminal && !quiet()
}

/// Whether the channel `console` uses the driver `null`, as in the tests of a project.
pub(crate) fn quiet() -> bool {
    driver() == "null"
}

fn driver() -> String {
    Config::get::<Logging>()
        .channels
        .get("console")
        .map_or_else(|| "console".to_string(), |channel| channel.driver.clone())
}

/// Write a text over the last one of `update()`, as `log-update` does: erase its lines and
/// write the new one. Out of a terminal, the text goes in lines of its own.
pub(crate) fn update(text: &str) {
    static LINES: AtomicUsize = AtomicUsize::new(0);

    if !live(Stream::Stdout) {
        simple(text);
        return;
    }

    let text = clean(&Color::apply(text));
    let count = LINES.swap(text.split('\n').count() + 1, Ordering::Relaxed);

    let _ = writeln!(std::io::stdout().lock(), "{}{text}", erase(count));
}

/// What erases the last `count` lines and puts the cursor at the start of the first one.
fn erase(count: usize) -> String {
    let mut erase = String::new();

    for index in 0..count {
        erase.push_str("\u{1b}[2K");

        if index + 1 < count {
            erase.push_str("\u{1b}[1A");
        }
    }

    if count > 0 {
        erase.push_str("\u{1b}[G");
    }

    erase
}

/// The text without control characters, but with its colors and its lines: another
/// sequence, as one that moves the cursor, could hide what was written before.
fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();

    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            let mut sequence = String::from(character);

            if characters.peek() == Some(&'[') {
                while let Some(&next) = characters.peek() {
                    sequence.push(next);
                    characters.next();

                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }

            if sequence.len() > 2 && sequence.ends_with('m') {
                clean.push_str(&sequence);
            }

            continue;
        }

        if !character.is_control() || character == '\n' || character == '\t' {
            clean.push(character);
        }
    }

    clean
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::{clean, erase};

    /// The sequence of `eraseLines()` of the package `ansi-escapes`, that `log-update` uses.
    #[test]
    fn erases_the_lines_as_log_update() {
        assert_eq!(erase(0), "");
        assert_eq!(erase(1), "\u{1b}[2K\u{1b}[G");
        assert_eq!(
            erase(3),
            "\u{1b}[2K\u{1b}[1A\u{1b}[2K\u{1b}[1A\u{1b}[2K\u{1b}[G"
        );
    }

    #[test]
    fn keeps_only_the_colors_the_new_lines_and_the_tabs() {
        assert_eq!(
            clean("\u{1b}[31mred\u{1b}[39m\n\tok\u{1b}[2J\u{1b}[1A\r\u{7}"),
            "\u{1b}[31mred\u{1b}[39m\n\tok"
        );
    }
}
