//! Write tags, with every attribute escaped.

use std::collections::BTreeMap;

use serde_json::Value;

/// The attributes of a tag, in the order they were first given. A name given twice keeps
/// its last value.
#[derive(Debug, Default)]
pub(crate) struct Attributes(Vec<(String, Value)>);

impl Attributes {
    pub(crate) fn set(mut self, name: &str, value: impl Into<Value>) -> Self {
        let value = value.into();

        match self.0.iter_mut().find(|(each, _)| each == name) {
            Some((_, each)) => *each = value,
            None => self.0.push((name.to_string(), value)),
        }
        self
    }

    pub(crate) fn all(self, attributes: &BTreeMap<String, Value>) -> Self {
        attributes.iter().fold(self, |attributes, (name, value)| {
            attributes.set(name, value.clone())
        })
    }

    fn write(&self) -> String {
        self.0
            .iter()
            .filter(|(name, _)| is_name(name))
            .filter_map(|(name, value)| match value {
                Value::Bool(true) => Some(format!(" {name}")),
                Value::Null | Value::Bool(false) => None,
                Value::String(text) if text.is_empty() => None,
                Value::String(text) => Some(format!(" {name}=\"{}\"", escape(text))),
                other => Some(format!(" {name}=\"{}\"", escape(&other.to_string()))),
            })
            .collect()
    }
}

/// `<link rel="stylesheet" href="...">`, which has no end tag.
pub(crate) fn void(tag: &str, attributes: &Attributes) -> String {
    format!("<{tag}{}>", attributes.write())
}

/// `<script type="module" src="..."></script>`.
pub(crate) fn empty(tag: &str, attributes: &Attributes) -> String {
    format!("<{tag}{}></{tag}>", attributes.write())
}

/// A name that cannot leave its attribute.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|each| each.is_whitespace() || each.is_control() || "\"'<>/=".contains(each))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::{Attributes, empty, void};

    #[test]
    fn a_value_cannot_leave_its_attribute() {
        let attributes = Attributes::default().set("src", "/a\"><script>&");

        assert_eq!(
            empty("script", &attributes),
            "<script src=\"/a&quot;&gt;&lt;script&gt;&amp;\"></script>"
        );
    }

    #[test]
    fn a_name_that_leaves_its_attribute_is_not_written() {
        let attributes = Attributes::default()
            .set("a onload=x", "1")
            .set("a>", true)
            .set("", true);

        assert_eq!(void("link", &attributes), "<link>");
    }

    #[test]
    fn true_writes_the_name_and_false_and_null_write_nothing() {
        let attributes = Attributes::default()
            .set("defer", true)
            .set("async", false)
            .set("nonce", ())
            .set("integrity", "")
            .set("data-order", 1);

        assert_eq!(void("link", &attributes), "<link defer data-order=\"1\">");
    }

    #[test]
    fn a_name_given_twice_keeps_its_place_and_its_last_value() {
        let attributes = Attributes::default()
            .set("type", "module")
            .set("src", "/a.js")
            .set("type", "text/javascript");

        assert_eq!(
            void("link", &attributes),
            "<link type=\"text/javascript\" src=\"/a.js\">"
        );
    }
}
