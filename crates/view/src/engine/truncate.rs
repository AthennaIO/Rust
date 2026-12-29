//! `truncate` and `excerpt` of Edge, a port of `truncatise` 0.0.8 (MIT, Mathew Kurian),
//! which `@poppinss/string` uses. The text is read in units of UTF-16, as JavaScript does.

use super::number::is_js_space;

/// The tags that have no end.
const SELF_CLOSING: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "keygen", "link", "menuitem",
    "meta", "param", "source", "track", "wbr",
];

/// Where the reader is: in the text, at the name of a tag, or at its attributes.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Text,
    Name,
    Attributes,
}

/// Cut a text after `length` characters, keeping its tags. Without `strict`, the cut waits
/// for the end of a word. With `strip`, the tags are dropped, as `excerpt` does. `suffix`
/// goes after a text that was cut.
pub(crate) fn truncatise(
    text: &str,
    length: f64,
    strict: bool,
    strip: bool,
    suffix: &str,
) -> String {
    let text = text.trim_matches(is_js_space);

    if text.is_empty() || (!strip && text.encode_utf16().count() as f64 <= length) {
        return text.to_string();
    }

    let mut text = text.to_string();

    if strip {
        text = without_tags(&without_comments(&with_breaks_as_spaces(&text)));
    }

    text = joined_paragraphs(&text);

    if strip && (text.contains("\n\n") || text.contains("\n\r\n")) {
        text = paragraphs(&text);
    }

    let units: Vec<u16> = text.encode_utf16().collect();
    let mut cut: Vec<u16> = Vec::with_capacity(units.len());
    let mut state = State::Text;
    let mut name: Vec<u16> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut characters = 0.0;
    let mut pointer = 0;

    while pointer < units.len() {
        let unit = units[pointer];

        match unit {
            0x3c => {
                if state == State::Text {
                    state = State::Name;
                    name.clear();
                }

                if !strip {
                    cut.push(unit);
                }
            }
            0x3e => {
                if state != State::Text {
                    state = State::Text;

                    let tag = String::from_utf16_lossy(&name).to_lowercase();

                    if tag == "/p" && strip {
                        cut.push(0x20);
                    }

                    if !SELF_CLOSING.contains(&tag.as_str()) {
                        if tag.contains('/') {
                            open.pop();
                        } else {
                            open.push(tag);
                        }
                    }
                }

                if !strip {
                    cut.push(unit);
                }
            }
            0x20 => {
                if state == State::Name {
                    state = State::Attributes;
                }

                if state == State::Text {
                    characters += 1.0;
                }

                if state == State::Text || !strip {
                    cut.push(unit);
                }
            }
            _ => {
                match state {
                    State::Text => characters += 1.0,
                    State::Name => name.push(unit),
                    State::Attributes => {}
                }

                if state == State::Text || !strip {
                    cut.push(unit);
                }
            }
        }

        let end_of_word = strict
            || !is_word_unit(unit)
            || units
                .get(pointer + 1)
                .is_none_or(|next| !is_word_unit(*next));

        if length <= characters && end_of_word {
            break;
        }

        pointer += 1;
    }

    if !strip {
        while let Some(tag) = open.pop() {
            if tag != "!--" {
                cut.extend("</".encode_utf16());
                cut.extend(tag.encode_utf16());
                cut.push(0x3e);
            }
        }
    }

    let mut cut = String::from_utf16_lossy(&cut);

    if pointer + 1 < units.len() {
        let paragraph = cut
            .get(cut.len().saturating_sub(4)..)
            .is_some_and(|end| end.eq_ignore_ascii_case("</p>"));

        if paragraph {
            let end = cut.split_off(cut.len() - 4);
            let before = cut.clone();

            cut.push_str(&expand(suffix, &end, &before));
            cut.push_str(&end);
        } else {
            cut.push_str(suffix);
        }
    }

    cut.trim_matches(is_js_space).to_string()
}

/// A unit that is part of a word for `truncatise`: `[a-zA-ZÇ-Ü']` without case, as
/// JavaScript reads it.
fn is_word_unit(unit: u16) -> bool {
    matches!(unit, 0x41..=0x5a | 0x61..=0x7a | 0x27 | 0xc7..=0xdc | 0xe7..=0xf6 | 0xf8..=0xfc)
}

/// The text of a suffix put before `</p>` by `String.replace`: `$$`, `$&`, `$1`, `` $` ``
/// and `$'` are read as JavaScript does.
fn expand(suffix: &str, end: &str, before: &str) -> String {
    let mut text = String::with_capacity(suffix.len());
    let mut chars = suffix.chars().peekable();

    while let Some(char) = chars.next() {
        if char != '$' {
            text.push(char);
            continue;
        }

        match chars.peek() {
            Some('$') => text.push('$'),
            Some('&') => text.push_str(end),
            Some('`') => text.push_str(before),
            Some('\'') => {}
            Some('1') => text.push_str(end),
            Some('0') => {
                let mut ahead = chars.clone();

                ahead.next();

                if ahead.peek() == Some(&'1') {
                    chars.next();
                    text.push_str(end);
                } else {
                    text.push('$');
                    continue;
                }
            }
            _ => {
                text.push('$');
                continue;
            }
        }

        chars.next();
    }

    text
}

/// `<br>` and `<br />` as a space, without case.
fn with_breaks_as_spaces(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find('<') {
        written.push_str(&rest[..start]);
        rest = &rest[start..];

        let tag = rest
            .get(1..3)
            .is_some_and(|name| name.eq_ignore_ascii_case("br"));
        let length = match (tag, rest.get(3..)) {
            (true, Some(after)) if after.starts_with(" />") => Some(6),
            (true, Some(after)) if after.starts_with('>') => Some(4),
            _ => None,
        };

        match length {
            Some(length) => {
                written.push(' ');
                rest = &rest[length..];
            }
            None => {
                written.push('<');
                rest = &rest[1..];
            }
        }
    }

    written.push_str(rest);
    written
}

/// A break of line, which `.` of JavaScript does not match.
fn is_line_break(char: char) -> bool {
    matches!(char, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Without the comments of HTML that end on their line.
fn without_comments(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find("<!--") {
        written.push_str(&rest[..start]);
        rest = &rest[start..];

        let line = rest[4..]
            .find(is_line_break)
            .map_or(rest.len(), |end| end + 4);

        match rest[4..line].find("-->") {
            Some(end) => rest = &rest[4 + end + 3..],
            None => {
                written.push('<');
                rest = &rest[1..];
            }
        }
    }

    written.push_str(rest);
    written
}

/// Without the tags: `<`, at least one character, and the first `>` after it.
fn without_tags(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find('<') {
        written.push_str(&rest[..start]);
        rest = &rest[start..];

        match rest[1..].find('>') {
            Some(end) if end > 0 => rest = &rest[end + 2..],
            _ => {
                written.push('<');
                rest = &rest[1..];
            }
        }
    }

    written.push_str(rest);
    written
}

/// `</p>`, breaks of line and `<p>` as `</p><p>`.
fn joined_paragraphs(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find("</p>") {
        written.push_str(&rest[..start + 4]);
        rest = &rest[start + 4..];

        let mut after = rest;
        let mut breaks = 0;

        while let Some(next) = after
            .strip_prefix("\r\n")
            .or_else(|| after.strip_prefix('\n'))
        {
            after = next;
            breaks += 1;
        }

        if breaks > 0 && after.starts_with("<p>") {
            rest = after;
        }
    }

    written.push_str(rest);
    written
}

/// Each line followed by an empty line, or by the end, in `<p>`.
fn paragraphs(text: &str) -> String {
    let mut written = String::with_capacity(text.len() + 16);
    let mut rest = text;

    while !rest.is_empty() {
        let line = rest.find(is_line_break).unwrap_or(rest.len());

        if line == 0 {
            let mut chars = rest.chars();

            written.extend(chars.next());
            rest = chars.as_str();
            continue;
        }

        let after = &rest[line..];
        let blank = ["\r\n\r\n", "\r\n\n", "\n\r\n", "\n\n"]
            .into_iter()
            .find(|blank| after.starts_with(blank));

        match (after.is_empty(), blank) {
            (true, _) => {
                written.push_str(&format!("<p>{rest}</p>"));
                rest = after;
            }
            (false, Some(blank)) => {
                written.push_str(&format!("<p>{}</p>", &rest[..line]));
                rest = &after[blank.len()..];
            }
            (false, None) => {
                written.push_str(&rest[..line]);
                rest = after;
            }
        }
    }

    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_suffix_as_a_replacement_of_javascript() {
        assert_eq!(expand("...", "</p>", "a"), "...");
        assert_eq!(expand("$$", "</p>", "a"), "$");
        assert_eq!(expand("$&$1$01", "</p>", "a"), "</p></p></p>");
        assert_eq!(expand("$`$'$2$", "</p>", "a"), "a$2$");
    }
}
