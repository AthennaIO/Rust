//! `Secret` does not exist in the Node.js version.

use athenna_common::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Config {
    url: String,
    key: Secret<String>,
}

#[test]
fn never_shows_the_value() {
    let config: Config =
        serde_json::from_value(json!({ "url": "a.com", "key": "sk_live" })).unwrap();
    let json = serde_json::to_string(&config).unwrap();

    assert_eq!(config.key.expose(), "sk_live");
    assert_eq!(json, r#"{"url":"a.com","key":"***"}"#);

    for text in [
        json,
        format!("{config:?}"),
        format!("{config:#?}"),
        config.key.to_string(),
    ] {
        assert!(!text.contains("sk_live"), "{text}");
    }
}

#[test]
fn only_the_configuration_sees_the_real_value_in_json() {
    let key = Secret::new("abc".to_string());

    assert_eq!(serde_json::to_value(&key).unwrap(), "***");
    assert_eq!(
        athenna_common::__private::with_exposed_secrets(|| serde_json::to_value(&key).unwrap()),
        "abc"
    );
    assert_eq!(serde_json::to_value(&key).unwrap(), "***");
}
