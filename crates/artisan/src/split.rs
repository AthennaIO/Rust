//! Splits the text of `Artisan::call()` as a shell does.

use crate::ArtisanError;

/// Split a text into arguments: spaces separate them, quotes keep spaces, and `\` keeps the
/// next character.
pub(crate) fn split(text: &str) -> Result<Vec<String>, ArtisanError> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut chars = text.chars();

    while let Some(char) = chars.next() {
        match char {
            '\'' => {
                started = true;

                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(inside) => current.push(inside),
                        None => return Err(ArtisanError::UnclosedQuote),
                    }
                }
            }
            '"' => {
                started = true;

                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(escaped @ ('"' | '\\')) => current.push(escaped),
                            Some(other) => {
                                current.push('\\');
                                current.push(other);
                            }
                            None => return Err(ArtisanError::UnclosedQuote),
                        },
                        Some(inside) => current.push(inside),
                        None => return Err(ArtisanError::UnclosedQuote),
                    }
                }
            }
            '\\' => {
                started = true;

                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            }
            char if char.is_whitespace() => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            char => {
                started = true;
                current.push(char);
            }
        }
    }

    if started {
        arguments.push(current);
    }

    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn splits_as_a_shell() {
        let cases = [
            ("greet Ana", vec!["greet", "Ana"]),
            ("greet  'Ana Lima'", vec!["greet", "Ana Lima"]),
            (r#"greet "Ana \"Lima\"""#, vec!["greet", r#"Ana "Lima""#]),
            (r"greet Ana\ Lima", vec!["greet", "Ana Lima"]),
            ("greet ''", vec!["greet", ""]),
            ("", vec![]),
        ];

        for (text, expected) in cases {
            assert_eq!(split(text).unwrap(), expected, "{text}");
        }
    }

    #[test]
    fn refuses_a_quote_that_is_not_closed() {
        assert!(split("greet 'Ana").is_err());
        assert!(split("greet \"Ana").is_err());
    }
}
