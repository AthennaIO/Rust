//! The tables in a text of SQL, with the ones that it changes.

/// Functions that have a `FROM` inside their parentheses.
const WITH_FROM: [&str; 4] = ["EXTRACT", "SUBSTRING", "TRIM", "OVERLAY"];
const STARTS: [&str; 5] = ["SELECT", "INSERT", "UPDATE", "DELETE", "WITH"];

/// Each table, and whether the text changes it. A text that is not SQL has none.
pub(super) fn tables(text: &str) -> Vec<(String, bool)> {
    let words = words(text);
    let upper: Vec<String> = words.iter().map(|word| word.to_uppercase()).collect();

    if !is_sql(&words, &upper) {
        return Vec::new();
    }

    let word = |index: usize| upper.get(index).map_or("", String::as_str);
    let mut found = Vec::new();
    // The word before each open parenthesis.
    let mut open: Vec<&str> = Vec::new();

    for index in 0..upper.len() {
        let before = index.checked_sub(1).map_or("", word);

        match word(index) {
            "(" => open.push(before),
            ")" => {
                open.pop();
            }
            "FROM" if open.last().is_some_and(|name| WITH_FROM.contains(name)) => {}
            // `a IS DISTINCT FROM b` compares two values.
            "FROM" if before == "DISTINCT" => {}
            "FROM" => add_list(&words, index + 1, before == "DELETE", &mut found),
            "JOIN" | "USING" => add(&words, index + 1, false, &mut found),
            "INTO" => add(&words, index + 1, true, &mut found),
            // `FOR UPDATE`, `DO UPDATE` and `ON UPDATE` name no table.
            "UPDATE" if !["FOR", "DO", "ON"].contains(&before) => {
                add(&words, index + 1, true, &mut found);
            }
            _ => {}
        }
    }

    // `WITH latest AS (...)`: a name of the query, and not a table.
    found.retain(|(name, _)| {
        let is_name = |index: usize| words[index].eq_ignore_ascii_case(name);

        !(0..words.len()).any(|index| {
            is_name(index)
                && word(index + 1) == "AS"
                && word(index + 2) == "("
                && ["WITH", ",", "RECURSIVE"].contains(&index.checked_sub(1).map_or("", word))
        })
    });
    found
}

/// `Update the order` is a text for a person, and `UPDATE orders SET ...` is not.
fn is_sql(words: &[String], upper: &[String]) -> bool {
    let (Some(first), Some(name)) = (words.first(), upper.first()) else {
        return false;
    };
    let is_one_case = first == name || *first == first.to_lowercase();
    let needs_set = name == "UPDATE" && !upper.iter().any(|word| word == "SET");

    is_one_case && !needs_set && STARTS.contains(&name.as_str())
}

/// The tables of `FROM orders o, users u`.
fn add_list(words: &[String], start: usize, writes: bool, found: &mut Vec<(String, bool)>) {
    add(words, start, writes, found);

    let rest = words.iter().enumerate().skip(start + 1).take(3);

    for (index, word) in rest {
        if word == "," {
            return add_list(words, index + 1, writes, found);
        }

        if !word
            .chars()
            .all(|char| char.is_alphanumeric() || char == '_')
        {
            return;
        }
    }
}

fn add(words: &[String], index: usize, writes: bool, found: &mut Vec<(String, bool)>) {
    let skipped = ["ONLY", "LATERAL", "TABLE"];
    let name = words
        .iter()
        .enumerate()
        .skip(index)
        .find(|(_, word)| !skipped.contains(&word.to_uppercase().as_str()));
    let Some((index, name)) = name else {
        return;
    };

    // `FROM generate_series(1, 7)` is a function, and `INTO orders (id)` is a table.
    if !writes && words.get(index + 1).is_some_and(|word| word == "(") {
        return;
    }

    let is_name = name
        .chars()
        .all(|char| char.is_alphanumeric() || "_.".contains(char));
    let is_word = ["SELECT", "VALUES", "SET"].contains(&name.to_uppercase().as_str());

    if is_name && !is_word && !name.starts_with(|char: char| char.is_ascii_digit()) {
        found.push((name.clone(), writes));
    }
}

/// The words and the signs, without the texts between quotes.
fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut is_open = false;
    let mut in_text = false;

    for char in text.chars() {
        if char == '\'' {
            in_text = !in_text;
            is_open = false;
        } else if in_text || char == '"' {
            // What is between quotes may have any word, and the ones of a name do not matter.
        } else if char.is_alphanumeric() || "_.{}".contains(char) {
            match words.last_mut() {
                Some(last) if is_open => last.push(char),
                _ => words.push(char.to_string()),
            }

            is_open = true;
        } else {
            is_open = false;

            if "(),;".contains(char) {
                words.push(char.to_string());
            }
        }
    }

    words
}
