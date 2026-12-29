use crate::{CommonError, Number, Parser};

impl Parser {
    /// Split a text, and remove the spaces around each part.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::string_to_array("rust, node ,go", ","), ["rust", "node", "go"]);
    /// ```
    pub fn string_to_array(text: &str, separator: &str) -> Vec<String> {
        text.split(separator)
            .map(|part| part.trim().to_string())
            .collect()
    }

    /// Join texts as a person writes a list: `1, 2 and 3`.
    ///
    /// For another language, use [`array_to_string_with`](Parser::array_to_string_with).
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::array_to_string(&["1", "2", "3"]), "1, 2 and 3");
    /// assert_eq!(Parser::array_to_string(&["1", "2"]), "1 and 2");
    /// ```
    pub fn array_to_string(values: &[impl AsRef<str>]) -> String {
        Self::array_to_string_with(values, ", ", " and ")
    }

    /// Join texts with a separator, and another one before the last text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::array_to_string_with(&["1", "2", "3"], ", ", " e "), "1, 2 e 3");
    /// assert_eq!(Parser::array_to_string_with(&["1", "2"], "|", "|"), "1|2");
    /// ```
    pub fn array_to_string_with(
        values: &[impl AsRef<str>],
        separator: &str,
        last_separator: &str,
    ) -> String {
        match values {
            [] => String::new(),
            [only] => only.as_ref().to_string(),
            [first @ .., last] => {
                let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();

                format!("{}{last_separator}{}", first.join(separator), last.as_ref())
            }
        }
    }

    /// Read the digits of a text as one number, and ignore everything else.
    ///
    /// `"100.000,00"` is `10000000`. To read the digits as separate numbers, use
    /// [`Number::extract_numbers`].
    ///
    /// # Errors
    ///
    /// Fails when the text has no digits, or when they are too many for a `u64`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::string_to_number("R$ 1.500")?, 1500);
    /// assert!(Parser::string_to_number("none").is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn string_to_number(text: &str) -> Result<u64, CommonError> {
        Number::extract_number(text).ok_or_else(|| CommonError::InvalidNumber(text.to_string()))
    }
}
