use athenna_config::{FromEnv as _, section};
use indexmap::IndexMap;

/// The configuration of the validator, the section `validator`.
///
/// # Examples
///
/// ```rust standalone_crate
/// use athenna_config::prelude::*;
/// use athenna_validator::ValidatorConfig;
///
/// #[config]
/// fn validator() -> ValidatorConfig {
///     ValidatorConfig {
///         messages: ValidatorConfig::messages([
///             ("required", "Fill in the {{ field }}"),
///             ("email.required", "We need your email"),
///         ]),
///     }
/// }
///
/// assert_eq!(Config::get::<ValidatorConfig>().messages["required"], "Fill in the {{ field }}");
/// ```
#[section("validator")]
#[derive(Debug, Clone)]
pub struct ValidatorConfig {
    /// The messages that replace the default ones.
    ///
    /// The key is the id of a rule, as `required`, or the path of a field and the rule, as
    /// `email.required` or `items.*.name.required`. The most precise key wins. The text
    /// may use `{{ field }}`, the name of the field, and the values of the rule, as
    /// `{{ max }}`.
    #[default]
    pub messages: IndexMap<String, String>,
}

impl Default for ValidatorConfig {
    /// The configuration of the environment, as when there is no `#[config]` function.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::ValidatorConfig;
    ///
    /// assert!(ValidatorConfig::default().messages.is_empty());
    /// ```
    fn default() -> Self {
        Self::from_env()
    }
}

impl ValidatorConfig {
    /// The messages of a list of keys and texts.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_validator::ValidatorConfig;
    ///
    /// let messages = ValidatorConfig::messages([("required", "Fill in the {{ field }}")]);
    ///
    /// assert_eq!(messages["required"], "Fill in the {{ field }}");
    /// ```
    pub fn messages<Key: Into<String>, Text: Into<String>>(
        messages: impl IntoIterator<Item = (Key, Text)>,
    ) -> IndexMap<String, String> {
        messages
            .into_iter()
            .map(|(key, text)| (key.into(), text.into()))
            .collect()
    }
}
