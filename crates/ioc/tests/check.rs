//! The check of `#[value]` at the boot. Its own binary, because its values are wrong.

use athenna_common::Exception;
use athenna_config::prelude::*;
use athenna_ioc::prelude::*;

#[service]
struct Mailer {
    #[value("app.nmae")]
    from: String,

    #[value("app.locale")]
    retries: u32,

    #[value("app.key")]
    key: Option<Secret<String>>,

    #[value("app.key")]
    key_number: u32,

    #[value("app.mailer.retries", default = 3)]
    fine: u32,
}

#[service]
struct Billing {
    #[value("billing.url")]
    url: String,
}

#[test]
fn lists_every_wrong_value_at_once() {
    let error = Ioc::check().unwrap_err();
    let IocError::Invalid(problems) = &error else {
        panic!("another error: {error}");
    };
    let fields: Vec<_> = problems
        .list()
        .iter()
        .map(|problem| format!("{}.{}", problem.service, problem.field))
        .collect();

    assert_eq!(fields.len(), 4, "{error}");
    assert!(fields.contains(&"Mailer.key_number".to_string()));
    assert!(fields.contains(&"Mailer.from".to_string()));
    assert!(fields.contains(&"Mailer.retries".to_string()));
    assert!(fields.contains(&"Billing.url".to_string()));
    assert!(
        error
            .to_string()
            .contains("`Mailer.retries`: `app.locale` expects"),
        "{error}"
    );
}

#[test]
fn a_wrong_value_uses_the_default_of_the_field() {
    let mailer = Ioc::get::<Mailer>();

    assert_eq!(mailer.from, "");
    assert_eq!(mailer.retries, 0);
    assert_eq!(mailer.fine, 3);
    assert_eq!(mailer.key_number, 0);
    assert!(mailer.key.is_none());
    assert_eq!(Ioc::get::<Billing>().url, "");
}

#[test]
fn the_problems_never_show_a_value() {
    Env::set("APP_KEY", "sentinel-7f3a");
    Config::clear();

    let error = Ioc::check().unwrap_err();
    let exception = Exception::from(error.clone());

    assert!(!error.to_string().contains("sentinel-7f3a"));
    assert!(!format!("{error:?}").contains("sentinel-7f3a"));
    assert!(!exception.to_json().to_string().contains("sentinel-7f3a"));
}
