//! Split a text into words, to write it in another case.

pub(crate) mod lodash;

/// Split where there is a symbol, where a lowercase letter meets an uppercase one, and
/// before the last capital of a sequence: `HTTPServer id` is `HTTP`, `Server` and `id`.
pub(crate) fn split(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let mut words = vec![String::new()];

    for (index, character) in characters.iter().enumerate() {
        if !character.is_alphanumeric() {
            words.push(String::new());
            continue;
        }

        let previous = index.checked_sub(1).map(|index| characters[index]);
        let next = characters.get(index + 1);
        let starts_word = character.is_uppercase()
            && previous.is_some_and(|previous| {
                let is_new_word = previous.is_lowercase() || previous.is_numeric();
                let ends_acronym =
                    previous.is_uppercase() && next.is_some_and(|next| next.is_lowercase());

                is_new_word || ends_acronym
            });

        if starts_word {
            words.push(String::new());
        }

        if let Some(word) = words.last_mut() {
            word.push(*character);
        }
    }

    words.retain(|word| !word.is_empty());
    words
}

/// Join the words after changing each one. The function receives the position too.
pub(crate) fn join(text: &str, separator: &str, change: impl Fn(usize, &str) -> String) -> String {
    let words = split(text);
    let words = words
        .iter()
        .enumerate()
        .map(|(index, word)| change(index, word));

    words.collect::<Vec<_>>().join(separator)
}

/// Capitalize a word after the first one of `camelCase` or `PascalCase`. A word that
/// starts with a digit keeps a `_` before it, so `line_1` comes back the same from
/// `line_1`, and `line1` from `line1`.
pub(crate) fn capitalize_after_first(index: usize, word: &str) -> String {
    match index > 0 && word.starts_with(|character: char| character.is_ascii_digit()) {
        true => format!("_{}", word.to_lowercase()),
        false => capitalize(word),
    }
}

/// Put the first letter in uppercase and the others in lowercase.
pub(crate) fn capitalize(word: &str) -> String {
    let mut characters = word.chars();
    let first = characters.next().into_iter().flat_map(char::to_uppercase);

    first
        .chain(characters.as_str().to_lowercase().chars())
        .collect()
}
