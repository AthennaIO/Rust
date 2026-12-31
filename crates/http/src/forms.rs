//! A form of a page that failed its validation goes back to the page, with its errors and
//! what the user typed, as Laravel does.

use athenna_common::{Result, Value};
use athenna_config::Config;

use crate::config::HttpConfig;
use crate::context::ErrorContext;
use crate::response::Response;
use crate::schema::Part;
use crate::session::{ERRORS, OLD_INPUT};

/// Send a form that failed its validation back to its page, with the errors and what the
/// user typed in the session. Only on a route with a session, for a client that does not
/// ask for JSON, and never to the same `GET`, which would fail again: the others get the
/// 422.
pub(crate) fn back_with_errors(ctx: &ErrorContext) -> Result<Option<Response>> {
    if ctx.error.code != "E_VALIDATION_ERROR"
        || !ctx.session.is_started()
        || ctx.request.expects_json()
    {
        return Ok(None);
    }

    let back = ctx.response.back_url();
    let is_read = matches!(ctx.request.method(), "GET" | "HEAD");

    if is_read && (back == ctx.request.original_host_url() || back == ctx.request.original_url()) {
        return Ok(None);
    }

    let mut errors = serde_json::Map::new();

    for detail in &ctx.error.details {
        if let (Some(field), Some(message)) = (detail["field"].as_str(), detail["message"].as_str())
            && let Value::Array(messages) = errors
                .entry(field)
                .or_insert_with(|| Value::Array(Vec::new()))
        {
            messages.push(Value::from(message));
        }
    }

    let mut hidden = Config::get::<HttpConfig>().session.dont_flash.clone();
    // A form of `GET` sends its fields in the query.
    let source = match is_read {
        true => Part::Query,
        false => Part::Body,
    };

    if let (Part::Body, Some(fields)) = (source, ctx.request.parts.write_only.get()) {
        hidden.extend(fields());
    }

    let input = flashable(ctx.request.parts.raw(source), "", &hidden).unwrap_or(Value::Null);

    ctx.session.flash(ERRORS, Value::Object(errors))?;
    ctx.session.flash(OLD_INPUT, input)?;
    ctx.session.went_back();

    ctx.response.redirect_to(&back).map(Some)
}

/// What of the body goes back to the form: never a password, a file, `_token`, nor a
/// hidden field, as the ones of `http.session.dont_flash`.
fn flashable(value: &Value, path: &str, hidden: &[String]) -> Option<Value> {
    match value {
        Value::Object(fields) if fields.contains_key(crate::upload::MARKER) => None,
        Value::Object(fields) => Some(Value::Object(
            fields
                .iter()
                .filter(|(key, _)| {
                    let full = join(path, key);

                    !(key.to_lowercase().contains("password")
                        || (path.is_empty() && *key == "_token")
                        || hidden.iter().any(|pattern| matches(pattern, &full)))
                })
                .filter_map(|(key, field)| {
                    flashable(field, &join(path, key), hidden).map(|field| (key.clone(), field))
                })
                .collect(),
        )),
        Value::Array(items) => Some(Value::Array(
            items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    flashable(item, &join(path, &index.to_string()), hidden)
                })
                .collect(),
        )),
        other => Some(other.clone()),
    }
}

/// A field inside another one, with a dot, as `card.number`.
pub(crate) fn join(path: &str, key: &str) -> String {
    match path {
        "" => key.to_string(),
        path => format!("{path}.{key}"),
    }
}

/// Tell if a field is the one of the pattern, where `*` is any item of a list or map, as
/// `cards.*.cvc`.
fn matches(pattern: &str, path: &str) -> bool {
    let mut pattern = pattern.split('.');
    let mut path = path.split('.');

    loop {
        match (pattern.next(), path.next()) {
            (None, None) => return true,
            (Some(expected), Some(found)) if expected == "*" || expected == found => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use athenna_common::json;

    use super::*;

    #[test]
    fn the_hidden_fields_never_go_back() {
        let body = json!({
            "_token": "abc",
            "name": "Ana",
            "password": "a secret",
            "passwordConfirmation": "a secret",
            "current_password": "old",
            "card": { "number": "4242", "holder": "Ana" },
            "cards": [{ "cvc": "123", "last": "4242" }],
            "avatar": { "$upload": "7" },
            "pin": "1234",
        });
        let hidden = vec![
            "card.number".to_string(),
            "cards.*.cvc".to_string(),
            "pin".to_string(),
        ];

        assert_eq!(
            flashable(&body, "", &hidden),
            Some(json!({
                "name": "Ana",
                "card": { "holder": "Ana" },
                "cards": [{ "last": "4242" }],
            }))
        );
    }

    #[test]
    fn a_pattern_matches_whole_fields() {
        assert!(matches("card.number", "card.number"));
        assert!(matches("cards.*.cvc", "cards.3.cvc"));
        assert!(!matches("card", "card.number"));
        assert!(!matches("card.number", "card"));
        assert!(!matches("cards.*.cvc", "cards.cvc"));
    }
}
