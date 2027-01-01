//! `ConfigTest` of the Node.js version, with sections instead of files.

use std::collections::BTreeMap;
use std::time::Duration;

use athenna_common::Enum;
use athenna_config::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Enum, Default)]
enum Level {
    #[default]
    Info,
    Debug,
}

#[section("demo")]
#[derive(Debug, Clone)]
struct Demo {
    #[env("DEMO_NAME", default = "Athenna")]
    name: String,

    #[env("DEMO_ENV", default = "test")]
    env: String,

    #[env("DEMO_ENVIRONMENTS", default = ["default"])]
    environments: Vec<String>,

    #[env("DEMO_TITLE")]
    title: Option<String>,

    #[env("DEMO_TAGS")]
    tags: Option<Vec<String>>,

    #[env("DEMO_KEY")]
    key: Option<Secret<String>>,

    #[default]
    settings: BTreeMap<String, Setting>,

    limits: Limits,
}

#[section(nested)]
#[derive(Debug, Clone, PartialEq)]
struct Limits {
    #[env("DEMO_PER_MINUTE", default = 60)]
    per_minute: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Setting {
    driver: String,
    root: Option<String>,
}

#[section("database")]
#[derive(Debug, Clone)]
struct Database {
    #[default]
    username: String,
}

/// A section that reads another one, as `database.ts` read `app.name` in Node.js.
#[config]
fn database() -> Database {
    Database {
        username: Config::get::<Demo>().name.clone(),
    }
}

#[section("services.billing")]
#[derive(Debug, Clone)]
struct Billing {
    #[env("BILLING_URL", default = "http://localhost:3300")]
    url: String,
}

/// A section that reads itself while it is built.
#[section("itself")]
#[derive(Debug, Clone)]
struct Itself {
    #[env("ITSELF_NAME", default = "from env")]
    name: String,
}

#[config]
fn itself() -> Itself {
    Itself {
        name: format!("{} and code", Config::get::<Itself>().name),
    }
}

/// Every type that a field may have, to check that a change keeps the others.
#[section("kinds")]
#[derive(Debug, Clone)]
struct Kinds {
    #[env("KINDS_TEXT", default = "text")]
    text: String,
    #[env("KINDS_NUMBER", default = 7)]
    number: u16,
    #[env("KINDS_NEGATIVE", default = -7)]
    negative: i64,
    #[env("KINDS_DECIMAL", default = 1.5)]
    decimal: f64,
    #[env("KINDS_FLAG", default = true)]
    flag: bool,
    #[env("KINDS_LETTER", default = 'a')]
    letter: char,
    #[env("KINDS_SECRET", default = "secret")]
    secret: Secret<String>,
    #[env("KINDS_TIMEOUT", seconds, default = 1.5)]
    timeout: Duration,
    #[env("KINDS_LEVEL", default = Level::Debug)]
    level: Level,
    #[env("KINDS_ENVIRONMENT", default = "staging")]
    environment: Environment,
    #[env("KINDS_PATH", default = "storage/app")]
    path: std::path::PathBuf,
    #[env("KINDS_LIST", default = [1, 2])]
    list: Vec<u8>,
    #[env("KINDS_JSON", default = serde_json::json!({ "a": 1 }))]
    json: serde_json::Value,
    #[env("KINDS_MAP")]
    map: BTreeMap<String, u8>,
}

#[test]
fn reads_a_section_by_its_fields() {
    let demo = Config::get::<Demo>();

    assert_eq!(demo.name, "Athenna");
    assert_eq!(demo.env, "test");
    assert_eq!(demo.environments, ["default"]);
    assert_eq!(demo.limits.per_minute, 60);
    assert_eq!(demo.title, None);
}

#[test]
fn reading_twice_shares_the_same_section() {
    let first = Config::get::<Demo>();
    let second = Config::get::<Demo>();

    assert!(std::ptr::eq(&*first, &*second));
}

#[test]
fn a_missing_variable_gives_the_default_of_the_field() {
    let kinds = Config::get::<Kinds>();

    assert_eq!(kinds.number, 7);
    assert_eq!(kinds.negative, -7);
    assert_eq!(kinds.timeout, Duration::from_millis(1500));
    assert_eq!(kinds.level, Level::Debug);
    assert_eq!(kinds.environment, "staging");
    assert_eq!(kinds.list, [1, 2]);
    assert!(kinds.map.is_empty());
}

#[test]
fn reads_each_type_from_the_environment() {
    Env::set("KINDS_NUMBER", "3000");
    Env::set("KINDS_FLAG", "false");
    Env::set("KINDS_TIMEOUT", "30");
    Env::set("KINDS_LEVEL", "info");
    Env::set("KINDS_LIST", "3, 4");
    Env::set("KINDS_MAP", r#"{"a": 1}"#);
    Env::set("KINDS_SECRET", "real");

    let kinds = Config::get::<Kinds>();

    assert_eq!(kinds.number, 3000);
    assert!(!kinds.flag);
    assert_eq!(kinds.timeout, Duration::from_secs(30));
    assert_eq!(kinds.level, Level::Info);
    assert_eq!(kinds.list, [3, 4]);
    assert_eq!(kinds.map["a"], 1);
    assert_eq!(kinds.secret.expose(), "real");
}

#[test]
fn a_config_function_reads_another_section() {
    Env::set("DEMO_NAME", "Ana");

    assert_eq!(Config::get::<Database>().username, "Ana");
}

#[test]
fn a_config_function_that_reads_itself_gets_the_environment() {
    assert_eq!(Config::get::<Itself>().name, "from env and code");
}

#[test]
fn checks_if_keys_exist() {
    assert!(Config::exists("demo.name"));
    assert!(Config::exists_all(&[
        "demo.name",
        "demo.env",
        "demo.limits.per_minute"
    ]));
    assert!(!Config::exists("not_found"));
    assert!(!Config::exists("demo.not_found"));
    assert!(!Config::exists("demo.name.not_found"));
    assert!(!Config::exists("demo.title"), "`None` does not exist");
    assert!(!Config::exists_all(&["demo.name.not_found1", "demo.name"]));
}

#[test]
fn checks_if_keys_do_not_exist() {
    assert!(!Config::not_exists("demo.name"));
    assert!(!Config::not_exists_all(&["demo.name", "demo.env"]));
    assert!(Config::not_exists("not_found"));
    assert!(Config::not_exists("demo.not_found"));
    assert!(Config::not_exists("demo.name.not_found"));
    assert!(Config::not_exists_all(&[
        "demo.name.not_found1",
        "demo.name.not_found2"
    ]));
}

#[test]
fn checks_if_a_value_is_one_of_these() {
    assert!(Config::is("demo.name", ["Athenna"]));
    assert!(Config::is("demo.name", ["Wrong", "WrongAgain", "Athenna"]));
    assert!(Config::is("demo.limits.per_minute", [60]));
    assert!(!Config::is("not_found", ["Athenna"]));
    assert!(!Config::is("demo.name", ["Hello"]));
}

#[test]
fn checks_if_a_value_is_none_of_these() {
    assert!(!Config::is_not("demo.name", ["Athenna"]));
    assert!(!Config::is_not(
        "demo.name",
        ["Wrong", "WrongAgain", "Athenna"]
    ));
    assert!(Config::is_not("not_found", ["Athenna"]));
    assert!(Config::is_not("demo.name", ["Hello"]));
}

#[test]
fn sets_values_by_key() {
    Config::set("demo.name", "Framework").unwrap();
    Config::set("demo.limits.per_minute", 10).unwrap();
    Config::set("demo.title", "Hello").unwrap();
    Config::set("services.billing.url", "http://localhost:1335").unwrap();

    let demo = Config::get::<Demo>();

    assert_eq!(demo.name, "Framework");
    assert_eq!(demo.limits.per_minute, 10);
    assert_eq!(demo.title.as_deref(), Some("Hello"));
    assert_eq!(Config::get::<Billing>().url, "http://localhost:1335");
}

#[test]
fn sets_a_whole_section_or_a_whole_map() {
    Config::set(
        "demo.settings",
        serde_json::json!({ "local": { "driver": "local", "root": "storage" } }),
    )
    .unwrap();
    Config::set(
        "demo.settings.s3",
        Setting {
            driver: "s3".to_string(),
            root: None,
        },
    )
    .unwrap();
    Config::set("demo.settings.local.root", "other").unwrap();

    let demo = Config::get::<Demo>();

    assert_eq!(demo.settings.len(), 2);
    assert_eq!(demo.settings["local"].root.as_deref(), Some("other"));
    assert_eq!(demo.settings["s3"].driver, "s3");

    Config::set(
        "services.billing",
        serde_json::json!({ "url": "http://localhost:9000" }),
    )
    .unwrap();

    assert_eq!(Config::get::<Billing>().url, "http://localhost:9000");
}

#[test]
fn a_wrong_name_says_which_names_exist() {
    let error = Config::set("demo.nam", "x").unwrap_err();

    assert_eq!(
        error,
        ConfigError::UnknownKey {
            key: "demo.nam".to_string(),
            hint: "`demo` has `name`, `env`, `environments`, `title`, `tags`, `key`, \
                   `settings`, `limits`"
                .to_string(),
        }
    );

    let error = Config::set("demo.limits.per_minut", 1).unwrap_err();

    assert!(
        error.to_string().contains("`demo.limits` has `per_minute`"),
        "{error}"
    );
    assert!(matches!(
        Config::set("nothing.here", 1),
        Err(ConfigError::UnknownKey { .. })
    ));
    assert!(matches!(
        Config::set("demo.name.inside", 1),
        Err(ConfigError::UnknownKey { .. })
    ));
}

#[test]
fn a_value_of_another_type_is_refused_and_nothing_changes() {
    let error = Config::set("demo.limits.per_minute", "many").unwrap_err();

    assert_eq!(
        error,
        ConfigError::WrongType {
            key: "demo.limits.per_minute".to_string(),
            expected: "u32".to_string(),
        }
    );
    assert_eq!(error.to_string(), "`demo.limits.per_minute` expects u32");
    assert!(Config::set("demo.name", 10).is_err());
    assert!(Config::set("kinds.level", "warning").is_err());
    assert!(Config::set("kinds.flag", "yes").is_err());
    assert_eq!(Config::get::<Demo>().limits.per_minute, 60);
    assert_eq!(Config::get::<Kinds>().level, Level::Debug);
}

#[test]
fn safe_set_only_fills_what_is_empty() {
    Config::safe_set("demo.name", "WillNotDefine").unwrap();
    Config::safe_set("demo.title", "WillDefine").unwrap();
    Config::safe_set(
        "demo.settings.local",
        serde_json::json!({ "driver": "local" }),
    )
    .unwrap();

    let demo = Config::get::<Demo>();

    assert_eq!(demo.name, "Athenna");
    assert_eq!(demo.title.as_deref(), Some("WillDefine"));
    assert_eq!(demo.settings["local"].driver, "local");
}

#[test]
fn pushes_values_to_lists() {
    Config::push("demo.environments", "http").unwrap();
    Config::push("demo.environments", ["repl", "console"]).unwrap();

    assert_eq!(
        Config::get::<Demo>().environments,
        ["default", "http", "repl", "console"]
    );
}

#[test]
fn pushes_values_to_a_list_that_is_none() {
    Config::push("demo.tags", "http").unwrap();

    assert_eq!(Config::get::<Demo>().tags, Some(vec!["http".to_string()]));
}

#[test]
fn pushing_to_a_value_that_is_not_a_list_fails() {
    assert_eq!(
        Config::push("demo.name", "http"),
        Err(ConfigError::NotList {
            key: "demo.name".to_string()
        })
    );
    assert!(Config::push("demo.environments", 1).is_err());
}

#[test]
fn deletes_values() {
    Config::delete("not_found.at_all").unwrap_err();
    Config::delete("demo.not_found").unwrap();
    Config::set("demo.title", "Hello").unwrap();
    Config::set(
        "demo.settings.local",
        serde_json::json!({ "driver": "local" }),
    )
    .unwrap();
    Config::set("demo.settings.s3", serde_json::json!({ "driver": "s3" })).unwrap();
    Config::delete("demo.title").unwrap();
    Config::delete("demo.settings.local").unwrap();

    let demo = Config::get::<Demo>();

    assert!(Config::not_exists("demo.title"));
    assert_eq!(demo.title, None);
    assert_eq!(demo.settings.keys().collect::<Vec<_>>(), ["s3"]);
    assert!(Config::exists("demo.name"));
}

#[test]
fn a_value_that_the_section_requires_cannot_be_deleted() {
    assert_eq!(
        Config::delete("demo.name"),
        Err(ConfigError::Required {
            key: "demo.name".to_string()
        })
    );
    assert_eq!(
        Config::delete("demo"),
        Err(ConfigError::Required {
            key: "demo".to_string()
        })
    );
    assert_eq!(Config::get::<Demo>().name, "Athenna");
}

#[test]
fn clear_reads_the_environment_again() {
    assert_eq!(Config::get::<Demo>().env, "test");

    Config::set("demo.env", "changed").unwrap();
    Env::set("DEMO_ENV", "example");
    Config::clear();

    assert_eq!(Config::get::<Demo>().env, "example");
}

#[test]
fn a_change_keeps_the_secrets_and_the_other_types() {
    let before = Config::get::<Kinds>();

    Config::set("kinds.text", "changed").unwrap();

    let after = Config::get::<Kinds>();

    // `Secret` has no `==`, so the rest is compared in its JSON, with the secret hidden.
    let json = |kinds: &Kinds| {
        let mut json = serde_json::to_value(kinds).unwrap();

        json.as_object_mut().unwrap().remove("text");
        json
    };

    assert_eq!(after.text, "changed");
    assert_eq!(after.secret.expose(), "secret");
    assert_eq!(json(&after), json(&before));
}

#[test]
fn sets_each_type_with_its_own_value() {
    Config::set("kinds.secret", Secret::new("new".to_string())).unwrap();
    Config::set("kinds.timeout", Duration::from_secs(5)).unwrap();
    Config::set("kinds.level", Level::Info).unwrap();
    Config::set("kinds.environment", "production").unwrap();
    Config::set("kinds.list", [9]).unwrap();

    let kinds = Config::get::<Kinds>();

    assert_eq!(kinds.secret.expose(), "new");
    assert_eq!(kinds.timeout, Duration::from_secs(5));
    assert_eq!(kinds.level, Level::Info);
    assert!(kinds.environment.is_production());
    assert_eq!(kinds.list, [9]);
    assert!(Config::is("kinds.secret", ["new"]));
}

#[test]
fn is_and_exists_read_a_section_that_was_never_read() {
    assert!(Config::is(
        "services.billing.url",
        ["http://localhost:3300"]
    ));
}

#[test]
fn the_app_section_has_the_values_of_node() {
    let app = Config::get::<App>();

    assert_eq!(app.name, "Athenna");
    assert!(app.environment.is_production());
    assert!(!app.debug);
    assert_eq!(app.locale, "en");
    assert!(app.key.is_none());
    assert!(app.prettify_exception);
}

#[test]
fn reads_the_previous_keys_separated_by_commas() {
    Env::set("APP_PREVIOUS_KEYS", "base64:b2xkLWtleQ==,old-text-key");
    Config::clear();

    let app = Config::get::<App>();
    let keys: Vec<&String> = app.previous_keys.iter().map(Secret::expose).collect();

    assert_eq!(keys, ["base64:b2xkLWtleQ==", "old-text-key"]);
    assert!(!format!("{:?}", app.previous_keys).contains("old-text-key"));
}

#[test]
fn has_no_previous_keys_by_default() {
    assert!(Config::get::<App>().previous_keys.is_empty());
}

#[test]
fn a_change_of_another_thread_is_seen_by_who_already_read_the_section() {
    Config::set("demo.name", "first").unwrap();
    assert_eq!(Config::get::<Demo>().name, "first");

    let kept = Config::get::<Demo>();

    std::thread::spawn(|| Config::set("demo.name", "second").unwrap())
        .join()
        .unwrap();

    assert_eq!(Config::get::<Demo>().name, "second");
    // Who holds a section keeps the values it read.
    assert_eq!(kept.name, "first");
}
