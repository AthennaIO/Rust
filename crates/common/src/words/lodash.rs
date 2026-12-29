//! How the keys of `Json` are split into words, for `camelCase` and `snake_case`.
//!
//! The rules differ from the ones of `Str`: a number is a word of its own, so
//! `address2` is `address_2`, and accents are removed, so `descrição` is `descricao`.
//! The keys must not change, because they are the fields of the APIs.

/// Write as `camelCase`.
pub(crate) fn camel(text: &str) -> String {
    let mut camel = String::with_capacity(text.len());

    for (index, word) in words(text).iter().enumerate() {
        let word = word.to_lowercase();

        match index {
            0 => camel.push_str(&word),
            _ => camel.push_str(&upper_first(&word)),
        }
    }

    camel
}

/// The first symbol in uppercase. A symbol can have more
/// than one character, as an emoji joined to the letter after it.
fn upper_first(word: &str) -> String {
    let characters: Vec<char> = word.chars().collect();
    let end = first_symbol(&characters).min(characters.len());
    let first: String = characters[..end].iter().collect();
    let rest: String = characters[end..].iter().collect();

    first.to_uppercase() + &rest
}

/// Where the first symbol ends.
fn first_symbol(text: &[char]) -> usize {
    let has_symbols = text.iter().any(|&character| {
        is_astral(character)
            || is_combining(character)
            || matches!(character, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}')
    });
    let Some(&first) = text.first() else {
        return 0;
    };

    if !has_symbols || (is_skin(first) && text.get(1).is_some_and(|&next| is_skin(next))) {
        return 1;
    }

    let end = match first {
        _ if is_regional(first) && text.get(1).is_some_and(|&next| is_regional(next)) => 2,
        _ if is_astral(first) => 1,
        _ => 1 + usize::from(text.get(1).is_some_and(|&next| is_combining(next))),
    };

    joined(text, end)
}

/// Write as `snake_case`.
pub(crate) fn snake(text: &str) -> String {
    let words: Vec<String> = words(text).iter().map(|word| word.to_lowercase()).collect();

    words.join("_")
}

/// The words of a text, after removing accents and apostrophes.
fn words(text: &str) -> Vec<String> {
    let characters: Vec<char> = deburr(text)
        .chars()
        .filter(|character| !matches!(character, '\'' | '\u{2019}'))
        .collect();
    let mut words = Vec::new();
    let mut index = 0;

    while index < characters.len() {
        match word_at(&characters, index) {
            Some(end) => {
                words.push(characters[index..end].iter().collect());
                index = end;
            }
            None => index += 1,
        }
    }

    words
}

/// Where the word that starts at `index` ends, trying the patterns in order.
fn word_at(text: &[char], index: usize) -> Option<usize> {
    lower_word(text, index)
        .or_else(|| upper_word(text, index))
        .or_else(|| mixed_word(text, index))
        .or_else(|| run(text, index, is_upper))
        .or_else(|| {
            ordinal(text, index, ["1ST", "2ND", "3RD", "TH"], |next| {
                next.is_ascii_lowercase()
            })
        })
        .or_else(|| {
            ordinal(text, index, ["1st", "2nd", "3rd", "th"], |next| {
                next.is_ascii_uppercase()
            })
        })
        .or_else(|| run(text, index, |character| character.is_ascii_digit()))
        .or_else(|| emoji(text, index))
}

/// `Hello` or `hello`, when a symbol, a capital or the end comes after it.
fn lower_word(text: &[char], index: usize) -> Option<usize> {
    let start = index + usize::from(is_upper(text[index]));
    let end = run(text, start, is_lower)?;

    match text.get(end) {
        Some(&next) if !is_break(next) && !is_upper(next) => None,
        _ => Some(end),
    }
}

/// `HTTP` in `HTTPServer`: the capitals before a capital that starts a word.
fn upper_word(text: &[char], index: usize) -> Option<usize> {
    let longest = run(text, index, |character| {
        is_upper(character) || is_misc(character)
    })?;

    (index + 1..=longest)
        .rev()
        .find(|&end| match text.get(end) {
            None => true,
            Some(&next) => {
                let starts_word =
                    is_upper(next) && text.get(end + 1).is_some_and(|&after| is_misc_lower(after));

                is_break(next) || starts_word
            }
        })
}

/// A capital or not, and then lowercase letters or letters of other alphabets.
fn mixed_word(text: &[char], index: usize) -> Option<usize> {
    let start = index + usize::from(is_upper(text[index]));

    run(text, start, is_misc_lower)
}

/// `1st`, `22nd` or `4TH`, when what comes after it ends the word.
///
/// `11th` is not one: the digit before `th` cannot be 1, 2 or 3.
fn ordinal(
    text: &[char],
    index: usize,
    endings: [&str; 4],
    other_case: fn(char) -> bool,
) -> Option<usize> {
    let digits = run(text, index, |character| character.is_ascii_digit()).unwrap_or(index);

    (index..=digits).rev().find_map(|start| {
        let end = ending(text, start, endings)?;
        let ends_word = match text.get(end) {
            None => true,
            Some(&next) => {
                let is_word = next.is_ascii_alphanumeric() || next == '_';

                !is_word || next == '_' || other_case(next)
            }
        };

        ends_word.then_some(end)
    })
}

/// Where `1st`, `2nd`, `3rd`, or a digit that is not 1, 2 or 3 with `th`, ends.
fn ending(text: &[char], start: usize, [first, second, third, th]: [&str; 4]) -> Option<usize> {
    let has = |at: usize, word: &str| {
        word.chars()
            .enumerate()
            .all(|(offset, letter)| text.get(at + offset) == Some(&letter))
    };

    for word in [first, second, third] {
        if has(start, word) {
            return Some(start + word.chars().count());
        }
    }

    let digit = *text.get(start)?;

    (digit.is_ascii_digit() && !matches!(digit, '1' | '2' | '3') && has(start + 1, th))
        .then_some(start + 3)
}

/// An emoji, with its color of skin, and the others joined to it.
fn emoji(text: &[char], index: usize) -> Option<usize> {
    let first = *text.get(index)?;
    let end = match first {
        _ if is_dingbat(first) => index + 1,
        _ if is_regional(first) && text.get(index + 1).is_some_and(|&next| is_regional(next)) => {
            index + 2
        }
        _ if is_astral(first) => index + 1,
        _ => return None,
    };

    Some(joined(text, end))
}

/// After a symbol, its variation, its color of skin and the symbols joined to it.
fn joined(text: &[char], end: usize) -> usize {
    let mut end = after_emoji(text, end);

    while text.get(end) == Some(&'\u{200d}') {
        let Some(&next) = text.get(end + 1) else {
            break;
        };
        let pair = is_regional(next) && text.get(end + 2).is_some_and(|&after| is_regional(after));

        end = after_emoji(text, end + if pair { 3 } else { 2 });
    }

    end
}

/// After an emoji, its variation and its color of skin, when it has them.
fn after_emoji(text: &[char], mut end: usize) -> usize {
    if text
        .get(end)
        .is_some_and(|&next| matches!(next, '\u{fe0e}' | '\u{fe0f}'))
    {
        end += 1;
    }

    if text
        .get(end)
        .is_some_and(|&next| is_combining(next) || is_skin(next))
    {
        end += 1;
    }

    end
}

/// Where a sequence of characters that pass `test` ends, when there is at least one.
fn run(text: &[char], start: usize, test: impl Fn(char) -> bool) -> Option<usize> {
    let length = text
        .get(start..)?
        .iter()
        .take_while(|&&character| test(character))
        .count();

    (length > 0).then_some(start + length)
}

fn is_upper(character: char) -> bool {
    character.is_ascii_uppercase() || matches!(character, '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{de}')
}

fn is_lower(character: char) -> bool {
    character.is_ascii_lowercase() || matches!(character, '\u{df}'..='\u{f6}' | '\u{f8}'..='\u{ff}')
}

/// The symbols and spaces that end a word.
fn is_break(character: char) -> bool {
    matches!(
        character,
        '\u{0}'..='\u{2f}'
            | '\u{3a}'..='\u{40}'
            | '\u{5b}'..='\u{60}'
            | '\u{7b}'..='\u{bf}'
            | '\u{d7}'
            | '\u{f7}'
            | '\u{2000}'..='\u{206f}'
            | '\u{1680}'
            | '\u{180e}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// Letters of other alphabets, such as `π`.
fn is_misc(character: char) -> bool {
    !(is_astral(character)
        || is_break(character)
        || character.is_ascii_digit()
        || is_dingbat(character)
        || is_lower(character)
        || is_upper(character))
}

fn is_misc_lower(character: char) -> bool {
    is_lower(character) || is_misc(character)
}

fn is_dingbat(character: char) -> bool {
    matches!(character, '\u{2700}'..='\u{27bf}')
}

/// A character outside the first 65,536, as most emojis. UTF-16 writes it with two units.
fn is_astral(character: char) -> bool {
    u32::from(character) > 0xffff
}

/// A color of skin, which changes the emoji before it.
fn is_skin(character: char) -> bool {
    matches!(character, '\u{1f3fb}'..='\u{1f3ff}')
}

/// A letter of a flag, such as `🇧`. Two of them are one flag.
fn is_regional(character: char) -> bool {
    matches!(character, '\u{1f1e6}'..='\u{1f1ff}')
}

/// The marks that join the letter before them, such as the accent of `é` written apart.
fn is_combining(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36f}' | '\u{fe20}'..='\u{fe2f}' | '\u{20d0}'..='\u{20ff}')
}

/// Remove the accents of the Latin letters: `ç` is `c` and
/// `æ` is `ae`.
fn deburr(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());

    for character in text.chars().filter(|&character| !is_combining(character)) {
        match LATIN.binary_search_by_key(&character, |&(letter, _)| letter) {
            Ok(position) => plain.push_str(LATIN[position].1),
            Err(_) => plain.push(character),
        }
    }

    plain
}

/// The Latin letters and how they are written without accents.
const LATIN: [(char, &str); 190] = [
    ('\u{c0}', "A"),
    ('\u{c1}', "A"),
    ('\u{c2}', "A"),
    ('\u{c3}', "A"),
    ('\u{c4}', "A"),
    ('\u{c5}', "A"),
    ('\u{c6}', "Ae"),
    ('\u{c7}', "C"),
    ('\u{c8}', "E"),
    ('\u{c9}', "E"),
    ('\u{ca}', "E"),
    ('\u{cb}', "E"),
    ('\u{cc}', "I"),
    ('\u{cd}', "I"),
    ('\u{ce}', "I"),
    ('\u{cf}', "I"),
    ('\u{d0}', "D"),
    ('\u{d1}', "N"),
    ('\u{d2}', "O"),
    ('\u{d3}', "O"),
    ('\u{d4}', "O"),
    ('\u{d5}', "O"),
    ('\u{d6}', "O"),
    ('\u{d8}', "O"),
    ('\u{d9}', "U"),
    ('\u{da}', "U"),
    ('\u{db}', "U"),
    ('\u{dc}', "U"),
    ('\u{dd}', "Y"),
    ('\u{de}', "Th"),
    ('\u{df}', "ss"),
    ('\u{e0}', "a"),
    ('\u{e1}', "a"),
    ('\u{e2}', "a"),
    ('\u{e3}', "a"),
    ('\u{e4}', "a"),
    ('\u{e5}', "a"),
    ('\u{e6}', "ae"),
    ('\u{e7}', "c"),
    ('\u{e8}', "e"),
    ('\u{e9}', "e"),
    ('\u{ea}', "e"),
    ('\u{eb}', "e"),
    ('\u{ec}', "i"),
    ('\u{ed}', "i"),
    ('\u{ee}', "i"),
    ('\u{ef}', "i"),
    ('\u{f0}', "d"),
    ('\u{f1}', "n"),
    ('\u{f2}', "o"),
    ('\u{f3}', "o"),
    ('\u{f4}', "o"),
    ('\u{f5}', "o"),
    ('\u{f6}', "o"),
    ('\u{f8}', "o"),
    ('\u{f9}', "u"),
    ('\u{fa}', "u"),
    ('\u{fb}', "u"),
    ('\u{fc}', "u"),
    ('\u{fd}', "y"),
    ('\u{fe}', "th"),
    ('\u{ff}', "y"),
    ('\u{100}', "A"),
    ('\u{101}', "a"),
    ('\u{102}', "A"),
    ('\u{103}', "a"),
    ('\u{104}', "A"),
    ('\u{105}', "a"),
    ('\u{106}', "C"),
    ('\u{107}', "c"),
    ('\u{108}', "C"),
    ('\u{109}', "c"),
    ('\u{10a}', "C"),
    ('\u{10b}', "c"),
    ('\u{10c}', "C"),
    ('\u{10d}', "c"),
    ('\u{10e}', "D"),
    ('\u{10f}', "d"),
    ('\u{110}', "D"),
    ('\u{111}', "d"),
    ('\u{112}', "E"),
    ('\u{113}', "e"),
    ('\u{114}', "E"),
    ('\u{115}', "e"),
    ('\u{116}', "E"),
    ('\u{117}', "e"),
    ('\u{118}', "E"),
    ('\u{119}', "e"),
    ('\u{11a}', "E"),
    ('\u{11b}', "e"),
    ('\u{11c}', "G"),
    ('\u{11d}', "g"),
    ('\u{11e}', "G"),
    ('\u{11f}', "g"),
    ('\u{120}', "G"),
    ('\u{121}', "g"),
    ('\u{122}', "G"),
    ('\u{123}', "g"),
    ('\u{124}', "H"),
    ('\u{125}', "h"),
    ('\u{126}', "H"),
    ('\u{127}', "h"),
    ('\u{128}', "I"),
    ('\u{129}', "i"),
    ('\u{12a}', "I"),
    ('\u{12b}', "i"),
    ('\u{12c}', "I"),
    ('\u{12d}', "i"),
    ('\u{12e}', "I"),
    ('\u{12f}', "i"),
    ('\u{130}', "I"),
    ('\u{131}', "i"),
    ('\u{132}', "IJ"),
    ('\u{133}', "ij"),
    ('\u{134}', "J"),
    ('\u{135}', "j"),
    ('\u{136}', "K"),
    ('\u{137}', "k"),
    ('\u{138}', "k"),
    ('\u{139}', "L"),
    ('\u{13a}', "l"),
    ('\u{13b}', "L"),
    ('\u{13c}', "l"),
    ('\u{13d}', "L"),
    ('\u{13e}', "l"),
    ('\u{13f}', "L"),
    ('\u{140}', "l"),
    ('\u{141}', "L"),
    ('\u{142}', "l"),
    ('\u{143}', "N"),
    ('\u{144}', "n"),
    ('\u{145}', "N"),
    ('\u{146}', "n"),
    ('\u{147}', "N"),
    ('\u{148}', "n"),
    ('\u{149}', "'n"),
    ('\u{14a}', "N"),
    ('\u{14b}', "n"),
    ('\u{14c}', "O"),
    ('\u{14d}', "o"),
    ('\u{14e}', "O"),
    ('\u{14f}', "o"),
    ('\u{150}', "O"),
    ('\u{151}', "o"),
    ('\u{152}', "Oe"),
    ('\u{153}', "oe"),
    ('\u{154}', "R"),
    ('\u{155}', "r"),
    ('\u{156}', "R"),
    ('\u{157}', "r"),
    ('\u{158}', "R"),
    ('\u{159}', "r"),
    ('\u{15a}', "S"),
    ('\u{15b}', "s"),
    ('\u{15c}', "S"),
    ('\u{15d}', "s"),
    ('\u{15e}', "S"),
    ('\u{15f}', "s"),
    ('\u{160}', "S"),
    ('\u{161}', "s"),
    ('\u{162}', "T"),
    ('\u{163}', "t"),
    ('\u{164}', "T"),
    ('\u{165}', "t"),
    ('\u{166}', "T"),
    ('\u{167}', "t"),
    ('\u{168}', "U"),
    ('\u{169}', "u"),
    ('\u{16a}', "U"),
    ('\u{16b}', "u"),
    ('\u{16c}', "U"),
    ('\u{16d}', "u"),
    ('\u{16e}', "U"),
    ('\u{16f}', "u"),
    ('\u{170}', "U"),
    ('\u{171}', "u"),
    ('\u{172}', "U"),
    ('\u{173}', "u"),
    ('\u{174}', "W"),
    ('\u{175}', "w"),
    ('\u{176}', "Y"),
    ('\u{177}', "y"),
    ('\u{178}', "Y"),
    ('\u{179}', "Z"),
    ('\u{17a}', "z"),
    ('\u{17b}', "Z"),
    ('\u{17c}', "z"),
    ('\u{17d}', "Z"),
    ('\u{17e}', "z"),
    ('\u{17f}', "s"),
];
