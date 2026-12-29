//! Big letters made of characters, with the font Standard of FIGlet, as the package
//! `figlet` of npm writes them. See `LICENSE-FIGLET.md`.

use std::collections::HashMap;
use std::sync::OnceLock;

use athenna_common::Color;

const STANDARD: &str = include_str!("../../fonts/standard.flf");

/// The font, read once.
struct Font {
    hardblank: char,
    height: usize,
    glyphs: HashMap<u32, Vec<Vec<char>>>,
}

fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();

    FONT.get_or_init(|| parse(STANDARD))
}

/// Read a font of FIGlet: a header, its comments, then the characters of ASCII, seven
/// German ones and the ones with a code before them.
fn parse(text: &str) -> Font {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(' ').collect();
    let hardblank = header
        .first()
        .and_then(|signature| signature.chars().nth(5))
        .unwrap_or('$');
    let number = |index: usize| {
        header
            .get(index)
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0)
    };
    let height = number(1);

    for _ in 0..number(5) {
        lines.next();
    }

    let mut glyphs = HashMap::new();
    let glyph = |lines: &mut std::str::Lines<'_>| -> Option<Vec<Vec<char>>> {
        let mut rows = Vec::with_capacity(height);

        for _ in 0..height {
            let line = lines.next()?;
            let end = line.chars().last().unwrap_or(' ');

            rows.push(line.trim_end_matches(end).chars().collect());
        }

        Some(rows)
    };
    let fixed = (32..=126).chain([196, 214, 220, 228, 246, 252, 223]);

    for code in fixed {
        match glyph(&mut lines) {
            Some(rows) => glyphs.insert(code, rows),
            None => break,
        };
    }

    while let Some(tag) = lines.next() {
        let Some(code) = tag.split_whitespace().next().and_then(code_of) else {
            break;
        };
        let Some(rows) = glyph(&mut lines) else {
            break;
        };

        glyphs.insert(code, rows);
    }

    Font {
        hardblank,
        height,
        glyphs,
    }
}

/// The code of a character with a tag: decimal, `0x` hexadecimal or `0` octal.
fn code_of(text: &str) -> Option<u32> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }

    if text.len() > 1 && text.starts_with('0') {
        return u32::from_str_radix(&text[1..], 8).ok();
    }

    text.parse().ok()
}

/// The text in big letters, one line for each row of the font. A character that the font
/// does not have is left out.
pub(crate) fn render(text: &str) -> String {
    let font = font();
    let mut rows: Vec<Vec<char>> = vec![Vec::new(); font.height];

    for character in text.chars() {
        let Some(glyph) = font.glyphs.get(&u32::from(character)) else {
            continue;
        };
        let overlap = rows
            .iter()
            .zip(glyph)
            .map(|(left, right)| overlap(left, right, font.hardblank))
            .min()
            .unwrap_or(0);

        for (row, right) in rows.iter_mut().zip(glyph) {
            *row = join(row, right, overlap, font.hardblank);
        }
    }

    rows.iter()
        .map(|row| {
            row.iter()
                .map(|&character| {
                    if character == font.hardblank {
                        ' '
                    } else {
                        character
                    }
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text in big letters, each character in the next color of red, yellow, green, cyan,
/// blue and magenta.
pub(crate) fn rainbow(text: &str) -> String {
    let colors = [
        Color::red(),
        Color::yellow(),
        Color::green(),
        Color::cyan(),
        Color::style().blue(),
        Color::style().magenta(),
    ];

    render(text)
        .chars()
        .enumerate()
        .map(|(index, character)| {
            if character.is_whitespace() {
                character.to_string()
            } else {
                colors[index % colors.len()].paint(character)
            }
        })
        .collect()
}

/// How many columns the next character may go over the text, in one row.
fn overlap(left: &[char], right: &[char], hardblank: char) -> usize {
    let length = left.len();

    if length == 0 {
        return 0;
    }

    let mut distance = 1;

    while distance <= length {
        let mut touched = false;

        for index in 0..distance.min(right.len()) {
            let (first, second) = (left[length - distance + index], right[index]);

            if first != ' ' && second != ' ' {
                touched = true;

                if smush(first, second, hardblank).is_none() {
                    return distance - 1;
                }
            }
        }

        if touched {
            return distance;
        }

        distance += 1;
    }

    length
}

/// Put the next character over the text, by `overlap` columns.
fn join(left: &[char], right: &[char], overlap: usize, hardblank: char) -> Vec<char> {
    let start = left.len().saturating_sub(overlap);
    let mut row: Vec<char> = left[..start].to_vec();

    for index in 0..overlap {
        let first = left.get(start + index).copied().unwrap_or(' ');
        let second = right.get(index).copied().unwrap_or(' ');
        let character = if first != ' ' && second != ' ' {
            smush(first, second, hardblank)
        } else {
            None
        };

        row.push(character.unwrap_or_else(|| universal(first, second, hardblank)));
    }

    row.extend(right.iter().skip(overlap));
    row
}

/// The character on top wins, unless it is a blank.
fn universal(first: char, second: char, hardblank: char) -> char {
    if second == ' ' || (second == hardblank && first != ' ') {
        first
    } else {
        second
    }
}

/// The rules of the font Standard to make two characters one: equal ones, the underscore,
/// the hierarchy of `| /\ [] {} () <>` and the opposite brackets.
fn smush(first: char, second: char, hardblank: char) -> Option<char> {
    if first == second && first != hardblank {
        return Some(first);
    }

    let underscore = "|/\\[]{}()<>";

    if first == '_' && underscore.contains(second) {
        return Some(second);
    }

    if second == '_' && underscore.contains(first) {
        return Some(first);
    }

    let classes: Vec<char> = "| /\\ [] {} () <>".chars().collect();
    let position = |character: char| classes.iter().position(|&class| class == character);

    if let (Some(one), Some(two)) = (position(first), position(second))
        && one != two
        && one.abs_diff(two) != 1
    {
        return Some(classes[one.max(two)]);
    }

    let pairs: Vec<char> = "[] {} ()".chars().collect();
    let pair = |character: char| pairs.iter().position(|&class| class == character);

    if let (Some(one), Some(two)) = (pair(first), pair(second))
        && one.abs_diff(two) <= 1
    {
        return Some('|');
    }

    None
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use athenna_common::Color;

    use super::{rainbow, render};

    /// What the package `figlet` 1.11.4 of npm writes.
    #[test]
    fn writes_as_the_figlet_of_npm() {
        let lines = |text: &str| -> Vec<String> {
            render(text)
                .split('\n')
                .map(|line| format!("{line}|"))
                .collect()
        };

        assert_eq!(
            lines("Hi"),
            [
                "  _   _ _ |",
                " | | | (_)|",
                " | |_| | ||",
                " |  _  | ||",
                " |_| |_|_||",
                "          |",
            ]
        );
        assert_eq!(
            lines("Athenna"),
            [
                "     _   _   _                            |",
                "    / \\ | |_| |__   ___ _ __  _ __   __ _ |",
                "   / _ \\| __| '_ \\ / _ \\ '_ \\| '_ \\ / _` ||",
                "  / ___ \\ |_| | | |  __/ | | | | | | (_| ||",
                " /_/   \\_\\__|_| |_|\\___|_| |_|_| |_|\\__,_||",
                "                                          |",
            ]
        );
        assert_eq!(
            lines("Hello, World!"),
            [
                "  _   _      _ _         __        __         _     _ _ |",
                " | | | | ___| | | ___    \\ \\      / /__  _ __| | __| | ||",
                " | |_| |/ _ \\ | |/ _ \\    \\ \\ /\\ / / _ \\| '__| |/ _` | ||",
                " |  _  |  __/ | | (_) |    \\ V  V / (_) | |  | | (_| |_||",
                " |_| |_|\\___|_|_|\\___( )    \\_/\\_/ \\___/|_|  |_|\\__,_(_)|",
                "                     |/                                 |",
            ]
        );
        assert_eq!(
            lines("v1.2.0"),
            [
                "        _   ____    ___  |",
                " __   _/ | |___ \\  / _ \\ |",
                " \\ \\ / / |   __) || | | ||",
                "  \\ V /| |_ / __/ | |_| ||",
                "   \\_/ |_(_)_____(_)___/ |",
                "                         |",
            ]
        );
        assert_eq!(
            lines("ÄÖÜäöüß"),
            [
                "  _   _ _   _ _   _ _   _ _   _ _   _  ___ |",
                " (_)_(_|_)_(_|_) (_|_)_(_|_)_(_|_) (_)/ _ \\|",
                "   /_\\  / _ \\| | | |/ _` |/ _ \\| | | | |/ /|",
                "  / _ \\| |_| | |_| | (_| | (_) | |_| | |\\ \\|",
                " /_/ \\_\\\\___/ \\___/ \\__,_|\\___/ \\__,_| ||_/|",
                "                                     |_|   |",
            ]
        );
    }

    /// Each character takes the next color of red, yellow, green, cyan, blue and magenta. A
    /// space or a new line is not painted, but it counts.
    #[test]
    fn paints_each_character_with_the_next_color() {
        Color::set_enabled(true);

        let painted = rainbow("Athenna");
        let palette = ["31", "33", "32", "36", "34", "35"];
        let mut index = 0;
        let mut seen = Vec::new();
        let mut rest = painted.as_str();

        while let Some(character) = rest.chars().next() {
            if let Some(after) = rest.strip_prefix("\u{1b}[") {
                let (code, after) = after.split_once('m').unwrap();
                let mut chars = after.chars();
                let letter = chars.next().unwrap();

                assert!(!letter.is_whitespace());
                assert_eq!(code, palette[index % palette.len()], "the color of {index}");
                assert!(chars.as_str().starts_with("\u{1b}[39m"));

                seen.push(code);
                rest = &chars.as_str()["\u{1b}[39m".len()..];
            } else {
                assert!(character.is_whitespace(), "{character:?} has no color");

                rest = &rest[character.len_utf8()..];
            }

            index += 1;
        }

        assert_eq!(index, render("Athenna").chars().count());
        assert!(palette.iter().all(|code| seen.contains(code)));
        assert!(painted.starts_with("     \u{1b}[35m_\u{1b}[39m   \u{1b}[36m_\u{1b}[39m"));
    }
}
