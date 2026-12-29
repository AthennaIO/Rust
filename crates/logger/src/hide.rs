//! Replaces with `***` the values of the fields whose name ends with a name of
//! `logging.hidden`, as `password` in `user_password`, at any depth, and the same names
//! written as `name=value` in any text, as `?token=...`. A `Secret<T>` is already `***`.

use regex::Regex;
use serde_json::{Map, Value};

/// What replaces a hidden value.
pub(crate) const HIDDEN: &str = "***";

/// The rule of one list of `logging.hidden`, built once for each configuration.
#[derive(Debug, Default)]
pub(crate) struct Hider {
    /// The names in lowercase.
    names: Vec<String>,
    /// The parameters of a query with those names, as `&api_key=...`.
    query: Option<Regex>,
    /// The password of a URL, as `https://ana:...@example.com`, when `password` is hidden.
    userinfo: Option<Regex>,
}

impl Hider {
    pub(crate) fn new(names: &[String]) -> Self {
        let names: Vec<String> = names
            .iter()
            .map(|name| name.trim().to_lowercase())
            .filter(|name| !name.is_empty())
            .collect();

        if names.is_empty() {
            return Self::default();
        }

        let alternatives = names
            .iter()
            .map(|name| regex::escape(name))
            .collect::<Vec<_>>()
            .join("|");
        let query = Regex::new(&format!(
            r#"(?i)((?:^|[?&;\s])[^=&#?\s"'<>]*(?:{alternatives})=)([^&#\s"'<>]*)"#
        ))
        .ok();
        let userinfo = names
            .iter()
            .any(|name| name == "password")
            .then(|| Regex::new(r#"(://[^:/@\s"'<>]*:)([^@/\s"'<>]+)(@)"#).ok())
            .flatten();

        Self {
            names,
            query,
            userinfo,
        }
    }

    /// Whether the field has a hidden name.
    pub(crate) fn hides(&self, key: &str) -> bool {
        if self.names.is_empty() {
            return false;
        }

        let key = key.to_lowercase();

        self.names.iter().any(|name| key.ends_with(name.as_str()))
    }

    /// Hide what the rule says in a value.
    pub(crate) fn value(&self, value: &mut Value) {
        if self.names.is_empty() {
            return;
        }

        match value {
            Value::Object(map) => self.map(map),
            Value::Array(items) => items.iter_mut().for_each(|item| self.value(item)),
            Value::String(text) => self.text(text),
            _ => {}
        }
    }

    pub(crate) fn map(&self, map: &mut Map<String, Value>) {
        for (key, value) in map.iter_mut() {
            let secret = self.hides(key)
                && matches!(value, Value::String(_) | Value::Number(_) | Value::Array(_));

            if secret {
                *value = Value::String(HIDDEN.to_string());
            } else {
                self.value(value);
            }
        }
    }

    /// Hide the values of the query of a URL, and its password.
    pub(crate) fn text(&self, text: &mut String) {
        if let Some(query) = &self.query
            && text.contains('=')
            && query.is_match(text)
        {
            *text = query.replace_all(text, "${1}***").into_owned();
        }

        if let Some(userinfo) = &self.userinfo
            && text.contains('@')
            && userinfo.is_match(text)
        {
            *text = userinfo.replace_all(text, "${1}***${3}").into_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn hider() -> Hider {
        Hider::new(&["password".into(), "token".into(), "api_key".into()])
    }

    #[test]
    fn a_field_that_ends_with_a_name_is_hidden_at_any_depth() {
        let mut value = json!({
            "user": { "Password": "p4ss", "name": "Ana" },
            "accessToken": "t0k3n",
            "items": [{ "api_key": 7 }],
        });

        hider().value(&mut value);

        assert_eq!(
            value,
            json!({
                "user": { "Password": "***", "name": "Ana" },
                "accessToken": "***",
                "items": [{ "api_key": "***" }],
            })
        );
    }

    #[test]
    fn an_object_with_a_hidden_name_is_looked_into() {
        let mut value = json!({ "token": { "kind": "bearer", "refresh_token": "r" } });

        hider().value(&mut value);

        assert_eq!(
            value,
            json!({ "token": { "kind": "bearer", "refresh_token": "***" } })
        );
    }

    #[test]
    fn the_query_and_the_password_of_a_url_are_hidden() {
        let mut text =
            "GET https://ana:s3cr3t@example.com/a?page=2&api_key=k3y&x_token=t#top".to_string();

        hider().text(&mut text);

        assert_eq!(
            text,
            "GET https://ana:***@example.com/a?page=2&api_key=***&x_token=***#top"
        );
    }

    #[test]
    fn a_form_and_a_text_with_a_name_and_a_value_are_hidden() {
        let mut form = "token=t0k3n&page=2".to_string();
        let mut text = "login failed for ana password=p4ss".to_string();

        hider().text(&mut form);
        hider().text(&mut text);

        assert_eq!(form, "token=***&page=2");
        assert_eq!(text, "login failed for ana password=***");
    }

    #[test]
    fn an_empty_list_hides_nothing() {
        let mut value = json!({ "password": "p4ss", "url": "/a?token=t" });

        Hider::new(&[]).value(&mut value);

        assert_eq!(value, json!({ "password": "p4ss", "url": "/a?token=t" }));
    }
}
