//! The cases of words of Edge, a port of `case-anything` 3.1.2 (MIT, Luca Ban), which
//! `@poppinss/string` uses.

use unicode_normalization::UnicodeNormalization;

use super::number::is_js_space;

/// A lowercase letter for `case-anything`: Latin, Latin-1 and Cyrillic.
fn is_lower(char: char) -> bool {
    matches!(char, 'a'..='z' | 'à'..='ö' | 'ø'..='ÿ' | 'а'..='я')
}

/// An uppercase letter for `case-anything`: Latin, Latin-1 and Cyrillic.
fn is_upper(char: char) -> bool {
    matches!(char, 'A'..='Z' | 'À'..='Ö' | 'Ø'..='ß' | 'А'..='Я')
}

/// The length of the word of `case-anything` that starts at `index`, when one does:
/// lowercase letters, a capital and lowercase letters, digits, or capitals not followed
/// by a lowercase letter.
fn word_at(chars: &[char], index: usize) -> Option<usize> {
    let run = |from: usize, test: fn(char) -> bool| {
        chars[from..].iter().take_while(|char| test(**char)).count()
    };
    let first = *chars.get(index)?;

    if is_lower(first) {
        return Some(run(index, is_lower));
    }

    if first.is_ascii_digit() {
        return Some(run(index, |char| char.is_ascii_digit()));
    }

    if !is_upper(first) {
        return None;
    }

    let lower = run(index + 1, is_lower);

    if lower > 0 {
        return Some(1 + lower);
    }

    // The capitals but the last, when a lowercase letter follows them.
    let capitals = run(index, is_upper);

    match chars.get(index + capitals) {
        Some(next) if is_lower(*next) => Some(capitals - 1),
        _ => Some(capitals),
    }
}

/// Each word of a text with the signs before it, as `getPartsAndIndexes()` of
/// `case-anything`: on spaces, or on the changes of case and the digits. What is left at the
/// end comes as signs without a word.
fn parts(chars: &[char], spaces: bool) -> Vec<(String, String)> {
    let trimmed = |chars: &[char]| {
        chars
            .iter()
            .collect::<String>()
            .trim_matches(is_js_space)
            .to_string()
    };
    let mut parts = Vec::new();
    let mut last = 0;
    let mut index = 0;

    while index < chars.len() {
        let length = match spaces {
            true => chars[index..]
                .iter()
                .take_while(|char| !is_js_space(**char))
                .count(),
            false => word_at(chars, index).unwrap_or(0),
        };

        if length == 0 {
            index += 1;
            continue;
        }

        parts.push((
            trimmed(&chars[last..index]),
            chars[index..index + length].iter().collect(),
        ));
        index += length;
        last = index;
    }

    let tail = trimmed(&chars[last..]);

    if !tail.is_empty() {
        parts.push((tail, String::new()));
    }

    parts
}

/// The words of a text, as `splitAndPrefix()` of `case-anything`: each word after the
/// first starts with the signs found before it, or with `prefix`. Without `keep_signs`, the
/// words lose their accents and their signs.
fn words(text: &str, keep_signs: bool, prefix: &str) -> Vec<String> {
    let text: String = text.trim_matches(is_js_space).nfc().collect();
    let chars: Vec<char> = text.chars().collect();
    let spaces = text.contains(' ');

    parts(&chars, spaces)
        .into_iter()
        .enumerate()
        .map(|(index, (found, part))| {
            let (found, part) = match keep_signs {
                true => (found, part),
                false => (
                    String::new(),
                    part.nfd()
                        .filter(|char| {
                            char.is_ascii_alphanumeric() || matches!(char, 'Ø' | 'ß' | 'ø')
                        })
                        .collect(),
                ),
            };
            let before = match found.is_empty() {
                true => prefix,
                false => found.as_str(),
            };

            if index == 0 {
                return found.clone() + &part;
            }

            if found.is_empty() && part.is_empty() {
                return String::new();
            }

            if spaces && found.is_empty() && prefix.chars().any(is_js_space) {
                return format!(" {part}");
            }

            format!("{before}{part}")
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// The first letter of a word in uppercase and the rest in lowercase, as `capitaliseWord()`
/// of `case-anything`: the signs before the first letter stay.
fn capitalize(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let first = chars
        .iter()
        .position(|char| is_lower(*char) || is_upper(*char) || char.is_ascii_digit());
    let text = |chars: &[char]| chars.iter().collect::<String>();

    match (first, chars.split_first()) {
        (Some(index), _) => {
            text(&chars[..=index]).to_uppercase() + &text(&chars[index + 1..]).to_lowercase()
        }
        // JavaScript changes the first unit of UTF-16, which changes nothing in a letter
        // outside the plane of the most used letters.
        (None, Some((first, rest))) if first.len_utf16() == 1 => {
            first.to_uppercase().collect::<String>() + &text(rest).to_lowercase()
        }
        (None, Some((first, rest))) => first.to_string() + &text(rest).to_lowercase(),
        (None, None) => String::new(),
    }
}

/// `camelCase` of Edge: `user-card` is `userCard`, `XMLHttpRequest` is `xmlHttpRequest`.
pub(crate) fn camel_case(text: &str) -> String {
    words(text, false, "")
        .iter()
        .enumerate()
        .map(|(index, word)| match index {
            0 => word.to_lowercase(),
            _ => capitalize(word),
        })
        .collect()
}

/// `pascalCase` of Edge: `user card` is `UserCard`.
pub(crate) fn pascal_case(text: &str) -> String {
    words(text, false, "")
        .iter()
        .map(|word| capitalize(word))
        .collect()
}

/// `snakeCase` of Edge: `userCard` is `user_card`.
pub(crate) fn snake_case(text: &str) -> String {
    words(text, false, "_").concat().to_lowercase()
}

/// `dashCase` of Edge: `userCard` is `user-card`, or `User-Card` when capitalized.
pub(crate) fn dash_case(text: &str, capitalized: bool) -> String {
    let words = words(text, false, "-");

    match capitalized {
        true => words.iter().map(|word| capitalize(word)).collect(),
        false => words.concat().to_lowercase(),
    }
}

/// `dotCase` of Edge: `userCard` is `user.Card`, or `user.card` in lowercase.
pub(crate) fn dot_case(text: &str, lower: bool) -> String {
    let text = words(text, false, ".").concat();

    match lower {
        true => text.to_lowercase(),
        false => text,
    }
}

/// `capitalCase` of Edge: each word capitalized, with its signs: `user_name` is
/// `User_Name`.
pub(crate) fn capital_case(text: &str) -> String {
    words(text, true, " ")
        .iter()
        .map(|word| capitalize(word))
        .collect()
}

/// `noCase` of Edge, from `no-case`: the words in lowercase, apart by a space. Only the
/// letters of ASCII and the digits stay.
pub(crate) fn no_case(text: &str) -> String {
    no_case_with(text, |word, _| word.to_lowercase())
}

/// `sentenceCase` of Edge: as [`no_case`], with the first letter in uppercase and the rest
/// of the first word as it was.
pub(crate) fn sentence_case(text: &str) -> String {
    no_case_with(text, |word, index| match index {
        0 => capitalize_first(word),
        _ => word.to_lowercase(),
    })
}

/// The words of `noCase`, each changed by `change`.
fn no_case_with(text: &str, change: impl Fn(&str, usize) -> String) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut split = Vec::with_capacity(chars.len());
    let mut index = 0;

    // `([a-z0-9])([A-Z])`, then `([A-Z])([A-Z][a-z])`, each apart by a mark.
    while index < chars.len() {
        let char = chars[index];

        match chars.get(index + 1) {
            Some(next)
                if (char.is_ascii_lowercase() || char.is_ascii_digit())
                    && next.is_ascii_uppercase() =>
            {
                split.extend([char, '\0', *next]);
                index += 2;
            }
            _ => {
                split.push(char);
                index += 1;
            }
        }
    }

    let mut marked = Vec::with_capacity(split.len());
    let mut index = 0;

    while index < split.len() {
        let char = split[index];

        match (split.get(index + 1), split.get(index + 2)) {
            (Some(next), Some(last))
                if char.is_ascii_uppercase()
                    && next.is_ascii_uppercase()
                    && last.is_ascii_lowercase() =>
            {
                marked.extend([char, '\0', *next, *last]);
                index += 3;
            }
            _ => {
                marked.push(char);
                index += 1;
            }
        }
    }

    // Everything but the letters of ASCII and the digits is a mark between words.
    let text: String = marked
        .into_iter()
        .map(|char| match char.is_ascii_alphanumeric() {
            true => char,
            false => '\0',
        })
        .collect();

    text.split('\0')
        .filter(|word| !word.is_empty())
        .enumerate()
        .map(|(index, word)| change(word, index))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The first letter in uppercase, the rest as it is.
fn capitalize_first(word: &str) -> String {
    let mut chars = word.chars();

    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `titleCase` of Edge, from `title-case`: each word with its first letter in uppercase,
/// but the small words of English inside the text, and words that already have a capital
/// inside. The breaks of line are dropped, as Edge does.
pub(crate) fn title_case(text: &str) -> String {
    let apart =
        |char: char| is_js_space(char) || matches!(char, ':' | '\u{2013}' | '\u{2014}' | '-');
    let chars: Vec<char> = text.chars().collect();
    let mut title = String::with_capacity(text.len());
    let mut index = 0;

    while index < chars.len() {
        let char = chars[index];
        let length = match (apart(char), is_line_break(char)) {
            (false, _) => chars[index..]
                .iter()
                .take_while(|char| !apart(**char))
                .count(),
            (true, true) => {
                index += 1;
                continue;
            }
            (true, false) => 1,
        };
        let token = &chars[index..index + length];
        let end = index + length;
        let colon = chars.get(end) != Some(&':')
            || chars.get(end + 1).is_some_and(|char| is_js_space(*char));

        if !is_manual_case(token)
            && (!has_small_word(token) || index == 0 || end == chars.len())
            && colon
        {
            let mut changed = false;

            for char in token {
                if !changed && is_title_letter(*char) {
                    title.extend(char.to_uppercase());
                    changed = true;
                } else {
                    title.push(*char);
                }
            }
        } else {
            title.extend(token);
        }

        index = end;
    }

    title
}

/// A break of line, which `.` of JavaScript does not match.
fn is_line_break(char: char) -> bool {
    matches!(char, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// A letter `titleCase` writes in uppercase: of ASCII, of Latin-1, or a digit.
fn is_title_letter(char: char) -> bool {
    char.is_ascii_alphanumeric() || ('\u{c0}'..='\u{ff}').contains(&char)
}

/// The word already has its own capitals, as `iOS`, or a dot inside, as `example.com`.
fn is_manual_case(token: &[char]) -> bool {
    token.windows(2).enumerate().any(|(index, pair)| {
        !is_line_break(pair[0])
            && (pair[1].is_ascii_uppercase()
                || (pair[1] == '.'
                    && token
                        .get(index + 2)
                        .is_some_and(|char| !is_line_break(*char))))
    })
}

/// The small words `titleCase` keeps in lowercase inside a title.
const SMALL_WORDS: &[&str] = &[
    "a", "ad", "an", "and", "as", "at", "because", "but", "by", "en", "for", "if", "in", "neither",
    "nor", "of", "on", "or", "only", "over", "per", "so", "some", "than", "that", "the", "to",
    "up", "upon", "v", "v.", "vs", "vs.", "versus", "via", "when", "with", "without", "yet",
];

/// The token has a small word between the edges of words, as `\b` of JavaScript reads them.
fn has_small_word(token: &[char]) -> bool {
    let word = |index: usize| {
        token
            .get(index)
            .is_some_and(|char| char.is_ascii_alphanumeric() || *char == '_')
    };
    let edge = |index: usize| match index {
        0 => word(0),
        _ => word(index - 1) != word(index),
    };

    (0..token.len()).filter(|start| edge(*start)).any(|start| {
        SMALL_WORDS.iter().any(|small| {
            let end = start + small.chars().count();

            end <= token.len()
                && token[start..end]
                    .iter()
                    .zip(small.chars())
                    .all(|(char, small)| char.to_ascii_lowercase() == small)
                && edge(end)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_camel_case_as_edge() {
        // The output of `camelCase()` of `@poppinss/string` 1.7.2, the one of Edge 6.5.1.
        let cases = [
            ("hello world", "helloWorld"),
            ("Hello World", "helloWorld"),
            ("helloWorld", "helloWorld"),
            ("HelloWorld", "helloWorld"),
            ("hello_world", "helloWorld"),
            ("hello-world", "helloWorld"),
            ("HELLO_WORLD", "helloWorld"),
            ("aBC", "aBc"),
            ("ABC", "abc"),
            ("abc", "abc"),
            ("FOO_bar-baz", "fooBarBaz"),
            ("docs.view.welcome", "docsViewWelcome"),
            ("user-card", "userCard"),
            ("user_card2", "userCard2"),
            ("address_line_1", "addressLine1"),
            ("item10Name", "item10Name"),
            ("XMLHttpRequest", "xmlHttpRequest"),
            ("iOS app", "iosApp"),
            ("São Paulo", "saoPaulo"),
            ("élan vital", "elanVital"),
            ("hello  world", "helloWorld"),
            (" hello ", "hello"),
            ("", ""),
            ("a", "a"),
            ("A", "a"),
            ("1abc", "1Abc"),
            ("abc1", "abc1"),
            ("abc_1", "abc1"),
            ("version 2.0", "version20"),
            ("foo--bar", "fooBar"),
            ("foo__bar", "fooBar"),
            ("foo.bar_baz-qux quux", "foobarbazquxQuux"),
            ("CamelCASEString", "camelCaseString"),
            ("getHTTPResponseCode", "getHttpResponseCode"),
            ("html5Parser", "html5Parser"),
            ("user@example.com", "userExampleCom"),
            ("it's ok", "itsOk"),
            ("x-y", "xY"),
            ("çãé ÇÃÉ", "caeCae"),
            ("snake_Case_Mixed", "snakeCaseMixed"),
            ("UPPER lower", "upperLower"),
            ("MixedUP", "mixedUp"),
            ("one2three", "one2Three"),
            ("ONE2THREE", "one2Three"),
            ("a.b.c", "aBC"),
            ("a1b2c3", "a1B2C3"),
            ("hello\tworld", "helloWorld"),
            ("emoji 😀 face", "emojiFace"),
            ("über straße", "uberStraße"),
            ("ÀB", "ab"),
            ("I am a TEAPOT", "iAmATeapot"),
        ];

        for (text, camel) in cases {
            assert_eq!(camel_case(text), camel, "{text}");
        }
    }
}
