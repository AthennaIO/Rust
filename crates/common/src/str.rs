use std::fmt::Display;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Ulid, Uuid, random, words};

/// What separates a prefix from the rest, as in `user::50bc9524`.
const PREFIX_SEPARATOR: &str = "::";

/// Digits that the check of a token takes. A CRC32 in base 30 never needs more.
const CRC_SIZE: usize = 7;

/// Create and change texts.
///
/// Everything random here comes from the operating system, so it is safe for tokens,
/// codes and passwords.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let id = Str::uuid();
/// let token = Str::random(40);
///
/// assert_eq!(token.len(), 40);
/// assert_eq!(Str::to_snake_case("createdAt"), "created_at");
/// ```
pub struct Str;

/// Random texts and identifiers.
impl Str {
    /// Create a random text with letters and digits, for tokens and passwords.
    ///
    /// Use at least 22 characters for something that nobody can guess.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::random(40).len(), 40);
    /// ```
    pub fn random(size: usize) -> String {
        random::text(random::DIGITS_AND_LETTERS, size)
    }

    /// Create a random token that can be checked without asking the database.
    ///
    /// The last 7 characters are calculated from the others. When a token arrives, use
    /// [`has_valid_crc`](Str::has_valid_crc) to refuse what is not one, such as a text
    /// that was cut in half. It is not a signature: anyone can create a token with a
    /// valid end.
    ///
    /// A size of 7 or less has no space for the check, so the text is only random.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let token = Str::random_with_crc(40);
    ///
    /// assert_eq!(token.len(), 40);
    /// assert!(Str::has_valid_crc(&token));
    /// ```
    pub fn random_with_crc(size: usize) -> String {
        if size <= CRC_SIZE {
            return Self::random(size);
        }

        let token = Self::random(size - CRC_SIZE);

        format!("{token}{}", crc(&token))
    }

    /// Check if a token was created by [`random_with_crc`](Str::random_with_crc).
    ///
    /// It only finds mistakes. Always look for the token in the database after it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let token = Str::random_with_crc(40);
    ///
    /// assert!(Str::has_valid_crc(&token));
    /// assert!(!Str::has_valid_crc(&token[1..]));
    /// ```
    pub fn has_valid_crc(token: &str) -> bool {
        let position = token
            .len()
            .checked_sub(CRC_SIZE)
            .filter(|position| *position > 0);
        let parts = position.and_then(|position| token.split_at_checked(position));

        parts.is_some_and(|(token, end)| crc(token) == end)
    }

    /// Create a random UUID, for the identifier of a row.
    ///
    /// It is a [`Uuid`], which uses less memory than a text. Use `to_string()` when a
    /// text is needed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let id: Uuid = Str::uuid();
    ///
    /// assert!(Is::uuid(&id.to_string()));
    /// ```
    pub fn uuid() -> Uuid {
        Uuid::new_v4()
    }

    /// Create a ULID: an identifier that starts with the time, so new ones come last
    /// when they are sorted.
    ///
    /// Who sees it can read when it was created.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let id: Ulid = Str::ulid();
    ///
    /// assert!(Is::ulid(&id.to_string()));
    /// ```
    pub fn ulid() -> Ulid {
        let mut bytes = [0; 16];
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();

        random::fill(&mut bytes);

        Ulid::from_parts(now.as_millis() as u64, u128::from_ne_bytes(bytes))
    }

    /// Create a code of 6 characters for a person to type, with digits and capitals.
    ///
    /// A code this short can be found by trying, so make it expire and limit the
    /// attempts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::otp().len(), 6);
    /// ```
    pub fn otp() -> String {
        random::text(random::DIGITS_AND_CAPITALS, 6)
    }

    /// Create a random color, such as `#1a2b3c`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::generate_random_color().len(), 7);
    /// ```
    pub fn generate_random_color() -> String {
        format!("#{:06x}", random::below(0x0100_0000))
    }
}

/// Prefixes, which say what an identifier is: `user::50bc9524`.
impl Str {
    /// Put a prefix before an identifier.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::inject_prefix("user", 10), "user::10");
    ///
    /// let id = Str::inject_prefix("user", Str::uuid());
    /// ```
    pub fn inject_prefix(prefix: &str, id: impl Display) -> String {
        format!("{prefix}{PREFIX_SEPARATOR}{id}")
    }

    /// Get the prefix of an identifier, or `None` when it has none.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::get_prefix("user::10"), Some("user"));
    /// assert_eq!(Str::get_prefix("10"), None);
    /// ```
    pub fn get_prefix(id: &str) -> Option<&str> {
        id.split_once(PREFIX_SEPARATOR).map(|(prefix, _)| prefix)
    }

    /// Get an identifier without its prefix.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::remove_prefix("user::10"), "10");
    /// assert_eq!(Str::remove_prefix("10"), "10");
    /// ```
    pub fn remove_prefix(id: &str) -> &str {
        id.split_once(PREFIX_SEPARATOR).map_or(id, |(_, id)| id)
    }

    /// Replace the prefix of an identifier, or add one when it has none.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::change_prefix("admin", "user::10"), "admin::10");
    /// ```
    pub fn change_prefix(prefix: &str, id: &str) -> String {
        Self::inject_prefix(prefix, Self::remove_prefix(id))
    }
}

/// Other ways to write the same words.
impl Str {
    /// Write as `helloWorld`.
    ///
    /// A word that starts with a number keeps a `_` before it, so the text comes back
    /// the same in `snake_case`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_camel_case("Hello world"), "helloWorld");
    /// assert_eq!(Str::to_camel_case("address_line_1"), "addressLine_1");
    /// assert_eq!(Str::to_snake_case("addressLine_1"), "address_line_1");
    /// ```
    pub fn to_camel_case(text: &str) -> String {
        words::join(text, "", |index, word| match index {
            0 => word.to_lowercase(),
            _ => words::capitalize_after_first(index, word),
        })
    }

    /// Write as `HelloWorld`. A word that starts with a number keeps a `_` before it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_pascal_case("Hello world"), "HelloWorld");
    /// assert_eq!(Str::to_pascal_case("item_10_name"), "Item_10Name");
    /// ```
    pub fn to_pascal_case(text: &str) -> String {
        words::join(text, "", words::capitalize_after_first)
    }

    /// Write as `hello_world`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_snake_case("Hello world"), "hello_world");
    /// ```
    pub fn to_snake_case(text: &str) -> String {
        words::join(text, "_", |_, word| word.to_lowercase())
    }

    /// Write as `HELLO_WORLD`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_constant_case("Hello world"), "HELLO_WORLD");
    /// ```
    pub fn to_constant_case(text: &str) -> String {
        words::join(text, "_", |_, word| word.to_uppercase())
    }

    /// Write as `Hello world`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_sentence_case("helloWorld"), "Hello world");
    /// ```
    pub fn to_sentence_case(text: &str) -> String {
        words::join(text, " ", |index, word| match index {
            0 => words::capitalize(word),
            _ => word.to_lowercase(),
        })
    }

    /// Write as `Hello World`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_capital_case("helloWorld"), "Hello World");
    /// ```
    pub fn to_capital_case(text: &str) -> String {
        words::join(text, " ", |_, word| words::capitalize(word))
    }

    /// Write as `hello.world`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_dot_case("Hello world"), "hello.world");
    /// ```
    pub fn to_dot_case(text: &str) -> String {
        words::join(text, ".", |_, word| word.to_lowercase())
    }

    /// Write as `hello world`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_no_case("helloWorld"), "hello world");
    /// ```
    pub fn to_no_case(text: &str) -> String {
        words::join(text, " ", |_, word| word.to_lowercase())
    }

    /// Write as `hello-world`, the usual way in URLs.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_dash_case("Hello world"), "hello-world");
    /// ```
    pub fn to_dash_case(text: &str) -> String {
        words::join(text, "-", |_, word| word.to_lowercase())
    }

    /// Write as `Hello-World`, the usual way in HTTP headers.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_header_case("content type"), "Content-Type");
    /// ```
    pub fn to_header_case(text: &str) -> String {
        words::join(text, "-", |_, word| words::capitalize(word))
    }
}

/// Changes in a text.
impl Str {
    /// Change a base64 text so it can be part of a URL.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::normalize_base64("a+b/c="), "a-b_c");
    /// ```
    pub fn normalize_base64(text: &str) -> String {
        text.replace('+', "-").replace('/', "_").replace('=', "")
    }

    /// Hide most of a token, to show which one it is without revealing it.
    ///
    /// `visible` is how many characters appear, and it is never more than half of them.
    /// The number at the end is how many are hidden.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::to_redacted_token("1234567890", 3), "123...+7");
    /// assert_eq!(Str::to_redacted_token("1234567890", 10), "12345...+5");
    /// ```
    pub fn to_redacted_token(token: &str, visible: usize) -> String {
        let size = token.chars().count();
        let visible = visible.min(size / 2);
        let start: String = token.chars().take(visible).collect();

        format!("{start}...+{}", size - visible)
    }

    /// Get the plural of a word in English.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::pluralize("company"), "companies");
    /// ```
    pub fn pluralize(word: &str) -> String {
        pluralizer::pluralize(word, 2, false)
    }

    /// Get the singular of a word in English.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::singularize("companies"), "company");
    /// ```
    pub fn singularize(word: &str) -> String {
        pluralizer::pluralize(word, 1, false)
    }

    /// Write the position of something in English: `1st`, `2nd`, `3rd`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Str::ordinalize(1), "1st");
    /// assert_eq!(Str::ordinalize(12), "12th");
    /// ```
    pub fn ordinalize(number: i64) -> String {
        let last_two = number.unsigned_abs() % 100;
        let ending = match last_two % 10 {
            _ if (11..=13).contains(&last_two) => "th",
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        };

        format!("{number}{ending}")
    }
}

/// Calculate the end of a token: its CRC32 in base 30, always with the same size.
fn crc(token: &str) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrst";

    let mut rest = crc32(token.as_bytes());
    let mut result = [b'0'; CRC_SIZE];

    for digit in result.iter_mut().rev() {
        *digit = DIGITS[(rest % 30) as usize];
        rest /= 30;
    }

    result.map(char::from).iter().collect()
}

/// The usual CRC32, the one of zip files. Tokens are short, so it needs no table.
fn crc32(bytes: &[u8]) -> u32 {
    let step = |crc: u32, _| (crc >> 1) ^ (0xEDB8_8320 & 0_u32.wrapping_sub(crc & 1));

    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), step)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_gives_the_standard_result() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc(""), "0000000");
    }
}
