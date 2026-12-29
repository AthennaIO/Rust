//! How a logger finds its channels.

mod support;

use athenna_config::Config;
use athenna_logger::prelude::*;
use serde_json::json;

#[allow(clippy::unwrap_used)]
fn configure(channels: Vec<(&str, Channel)>) {
    Config::set("logging.channels", Logging::channels(channels)).unwrap();
}

#[test]
fn log_writes_in_the_default_channel() {
    configure(vec![("stack", support::memory("cli"))]);

    Log::info("Order shipped");

    assert_eq!(support::line(), "[  info  ] Order shipped");
}

#[test]
fn log_channel_default_comes_from_log_channel() {
    configure(vec![
        ("audit", support::memory("cli")),
        ("stack", Channel::null()),
    ]);
    Config::set("logging.default", "audit").unwrap();

    Log::info("To the audit");
    Log::channel("default").unwrap().info("Also to the audit");

    assert_eq!(
        support::lines(),
        ["[  info  ] To the audit", "[  info  ] Also to the audit"]
    );
    assert_eq!(
        DriverFactory::get_channel_config("default")
            .unwrap()
            .formatter_name(),
        "cli"
    );
}

#[test]
fn a_channel_writes_its_level_and_above() {
    configure(vec![("stack", support::memory("cli").level(Level::Warn))]);

    Log::trace("no");
    Log::debug("no");
    Log::info("no");
    Log::success("no");
    Log::warn("warn");
    Log::error("error");
    Log::fatal("fatal");

    assert_eq!(
        support::lines(),
        ["[  warn  ] warn", "[  error  ] error", "[  fatal  ] fatal"]
    );
}

#[test]
fn a_channel_without_a_level_writes_info_and_above() {
    support::install();
    configure(vec![("stack", Channel::new("memory").formatter("cli"))]);

    Log::debug("no");
    Log::info("yes");

    assert_eq!(support::lines(), ["[  info  ] yes"]);
}

#[test]
fn a_level_that_does_not_exist_is_refused_by_the_configuration() {
    configure(vec![("stack", support::memory("cli"))]);

    assert!(Config::set("logging.channels.stack.level", "warning").is_err());
    assert!(Config::set("logging.channels.stack.level", "error").is_ok());
}

#[test]
fn a_change_of_the_configuration_is_seen_by_the_next_log() {
    configure(vec![("stack", support::memory("cli"))]);
    Log::info("first");

    configure(vec![("stack", support::memory("json"))]);
    Log::info("second");

    let lines = support::lines();

    assert_eq!(lines[0], "[  info  ] first");
    assert!(
        lines[1].starts_with(r#"{"level":"info","msg":"second""#),
        "{}",
        lines[1]
    );
}

#[test]
fn a_channel_that_is_not_configured_is_an_error() {
    configure(vec![]);

    let error = Log::channel("audit").unwrap_err();

    assert_eq!(
        error,
        LoggerError::NotImplementedConfig {
            channel: "audit".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "the channel `audit` is not in the configuration `logging.channels`"
    );
}

#[test]
fn channel_or_vanilla_uses_the_configuration_and_then_the_channel_of_node() {
    configure(vec![("request", support::memory("cli"))]);

    Log::channel_or_vanilla("request").info("To the configured channel");
    // `cronjob` is not configured, so it is the console of Node.js, with `json`.
    Log::channel_or_vanilla("cronjob").debug("To the terminal");

    assert_eq!(support::lines(), ["[  info  ] To the configured channel"]);
}

#[test]
fn without_configuration_the_default_is_the_stack_of_node() {
    configure(vec![("application", support::memory("cli"))]);

    Log::info("To the application, through the stack of Node.js");

    assert_eq!(
        support::line(),
        "[  info  ] To the application, through the stack of Node.js"
    );
}

#[test]
fn a_stack_writes_in_each_of_its_channels() {
    configure(vec![
        ("stack", Channel::stack(["first", "second"])),
        ("first", support::memory("cli")),
        ("second", support::memory("json").level(Level::Error)),
    ]);

    Log::info("only the first");
    Log::error("both");

    let lines = support::lines();

    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], "[  info  ] only the first");
    assert_eq!(lines[1], "[  error  ] both");
    assert!(lines[2].contains(r#""msg":"both""#));
}

#[test]
fn the_options_of_a_stack_replace_the_ones_of_its_channels() {
    configure(vec![
        (
            "stack",
            Channel::stack(["first"])
                .formatter("json")
                .level(Level::Error),
        ),
        ("first", support::memory("cli")),
    ]);

    Log::warn("no");
    Log::error("yes");

    assert!(support::line().starts_with(r#"{"level":"error""#));
}

#[test]
fn a_stack_that_has_itself_is_an_error() {
    configure(vec![
        ("stack", Channel::stack(["inner"])),
        ("inner", Channel::stack(["stack"])),
    ]);

    let error = Log::channel("stack").unwrap_err();

    assert_eq!(
        error,
        LoggerError::StackLoop {
            channel: "stack".into()
        }
    );
}

#[test]
fn a_stack_with_a_channel_that_does_not_exist_is_an_error() {
    configure(vec![("stack", Channel::stack(["nothing"]))]);

    assert_eq!(
        Log::channel("stack").unwrap_err(),
        LoggerError::NotImplementedConfig {
            channel: "nothing".into()
        }
    );
}

#[test]
fn a_driver_that_does_not_exist_is_an_error() {
    configure(vec![("stack", Channel::new("papertrail"))]);

    assert_eq!(
        Log::channel("stack").unwrap_err(),
        LoggerError::NotFoundDriver {
            name: "papertrail".into()
        }
    );
    assert!(DriverFactory::get_channel_config("stack").is_err());
}

#[test]
fn a_driver_of_the_project_receives_its_channel() {
    configure(vec![("audit", support::memory("simple"))]);

    let channel = DriverFactory::get_channel_config("audit").unwrap();

    assert_eq!(channel.formatter_name(), "simple");
    assert!(DriverFactory::available_drivers().contains(&"memory".to_string()));
    assert!(DriverFactory::create_driver("memory", |_| Silent).is_err());

    DriverFactory::fabricate("audit")
        .unwrap()
        .transport(&Message::new(Level::Info, "Direct"));

    assert!(support::line().ends_with(") Direct"));
}

struct Silent;

impl Driver for Silent {
    fn transport(&self, _: &Message) {}
}

#[test]
fn a_log_inside_a_driver_is_not_written_again() {
    struct Loud;

    impl Driver for Loud {
        fn transport(&self, message: &Message) {
            Log::info(format!("again: {}", message.text()));
        }
    }

    DriverFactory::create_driver("loud", |_| Loud).unwrap();
    configure(vec![
        ("stack", Channel::stack(["loud", "memory"])),
        ("loud", Channel::new("loud")),
        ("memory", support::memory("cli")),
    ]);

    Log::info("once");

    assert_eq!(support::lines(), ["[  info  ] once"]);
}

#[test]
fn a_driver_that_panics_loses_only_its_log() {
    struct Broken;

    impl Driver for Broken {
        #[allow(clippy::panic)]
        fn transport(&self, _: &Message) {
            panic!("the driver is broken");
        }
    }

    DriverFactory::create_driver("broken", |_| Broken).unwrap();
    configure(vec![
        ("stack", Channel::stack(["broken", "memory"])),
        ("broken", Channel::new("broken")),
        ("memory", support::memory("cli")),
    ]);

    Log::info("still written");

    assert_eq!(support::lines(), ["[  info  ] still written"]);
}

#[test]
fn config_replaces_the_options_of_the_channel() {
    configure(vec![("stack", support::memory("cli").level(Level::Error))]);

    let log = Log::config().level(Level::Trace).formatter("simple");

    log.trace("each step");
    Log::trace("not written: the default keeps its options");

    assert!(support::line().starts_with("[TRACE] - "));
}

#[test]
fn the_options_replace_the_ones_of_each_channel_of_a_stack() {
    configure(vec![
        ("stack", Channel::stack(["first", "second"])),
        ("first", support::memory("cli").level(Level::Error)),
        ("second", support::memory("json").level(Level::Error)),
    ]);

    Log::config()
        .level(Level::Debug)
        .formatter("none")
        .debug("both");

    assert_eq!(support::lines(), ["both", "both"]);
}

#[test]
fn the_options_of_a_vanilla_logger_build_it_again() {
    let log = Log::vanilla(support::memory("cli").level(Level::Error)).unwrap();

    log.level(Level::Info).info("written");
    log.info("not written: the logger keeps its options");

    assert_eq!(support::lines(), ["[  info  ] written"]);
}

#[test]
fn a_formatter_that_does_not_exist_keeps_the_vanilla_logger_as_it_was() {
    let log = Log::vanilla(support::memory("cli")).unwrap();

    log.formatter("nothing").info("still written");

    assert_eq!(support::lines(), ["[  info  ] still written"]);
}

#[test]
fn create_keeps_the_channel_and_its_options() {
    configure(vec![
        ("audit", support::memory("json")),
        ("stack", Channel::null()),
    ]);

    let log = Log::channel("audit")
        .unwrap()
        .create(json!({ "namespace": "Orders" }));

    log.info("Shipped");

    assert_eq!(support::json()["namespace"], "Orders");
}

#[test]
fn vanilla_builds_the_channel_at_once() {
    support::install();

    assert_eq!(
        Log::vanilla(Channel::new("nothing")).unwrap_err(),
        LoggerError::NotFoundDriver {
            name: "nothing".into()
        }
    );
    assert!(Log::standalone(Channel::null()).is_ok());
}

#[cfg(feature = "slack")]
#[test]
fn the_secret_url_of_a_webhook_stays_after_a_change_of_its_level() {
    configure(vec![(
        "alerts",
        Channel::slack("https://hooks.slack.com/services/T0/B0/s3cr3t".into()),
    )]);

    Config::set("logging.channels.alerts.level", "error").unwrap();

    let channel = DriverFactory::get_channel_config("alerts").unwrap();

    assert_eq!(channel.level, Some(Level::Error));
    assert_eq!(
        channel.url.as_ref().map(|url| url.expose().as_str()),
        Some("https://hooks.slack.com/services/T0/B0/s3cr3t")
    );
    assert!(!format!("{channel:?}").contains("s3cr3t"));
}

#[test]
fn the_location_is_where_the_log_was_written() {
    configure(vec![("stack", support::memory("json"))]);

    let line = line!() + 1;
    Log::info("here");

    assert_eq!(
        support::json()["location"],
        format!("crates/logger/tests/channels.rs:{line}")
    );
}

#[test]
fn the_drivers_of_the_framework_are_listed() {
    let drivers = DriverFactory::available_drivers();

    for driver in ["console", "file", "null", "stack"] {
        assert!(
            drivers.contains(&driver.to_string()),
            "{driver}: {drivers:?}"
        );
    }

    #[cfg(all(
        feature = "otel",
        feature = "slack",
        feature = "discord",
        feature = "telegram"
    ))]
    for driver in ["otel", "slack", "discord", "telegram"] {
        assert!(
            drivers.contains(&driver.to_string()),
            "{driver}: {drivers:?}"
        );
    }

    assert!(!drivers.contains(&"lambda".to_string()) && !drivers.contains(&"loki".to_string()));
}

#[test]
fn create_writes_its_fields_through_a_stack() {
    configure(vec![
        ("stack", Channel::stack(["first", "second"])),
        ("first", support::memory("json")),
        ("second", support::memory("json")),
    ]);

    Log::create(json!({ "namespace": "UserService" })).error("failed to retrieve user");

    let lines = support::lines();

    assert_eq!(lines.len(), 2);

    for line in lines {
        let json: serde_json::Value = serde_json::from_str(&line).unwrap();

        assert_eq!(json["namespace"], "UserService");
        assert_eq!(json["level"], "error");
        assert_eq!(json["msg"], "failed to retrieve user");
    }
}
