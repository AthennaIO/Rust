//! Based on `EnumTest` of the Node.js version.

use std::collections::HashSet;

use athenna_common::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Enum)]
#[values(rename_all = "UPPERCASE")]
enum Frequency {
    Daily,
    Weekly,
    Biweekly,
}

impl Frequency {
    /// Calendars do not know `Biweekly`: for them, it is every 2 weeks.
    fn to_rfc(self, interval: u32) -> (Self, u32) {
        match self {
            Self::Biweekly => (Self::Weekly, 2),
            other => (other, interval),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Enum)]
enum Event {
    MessageSent,
    #[value("messages.upsert")]
    Upsert,
    #[value("0")]
    Zero,
}

#[test]
fn converts_from_and_to_text() {
    assert_eq!(Frequency::Biweekly.as_str(), "BIWEEKLY");
    assert_eq!(Event::MessageSent.to_string(), "message_sent");
    assert_eq!("messages.upsert".parse(), Ok(Event::Upsert));
    assert_eq!("0".parse(), Ok(Event::Zero));
}

#[test]
fn says_what_it_accepts_when_the_text_is_wrong() {
    let error = "daily".parse::<Frequency>().unwrap_err();
    let exception = Exception::from(error.clone());

    assert_eq!(
        error.to_string(),
        "`daily` is not one of: DAILY, WEEKLY, BIWEEKLY"
    );
    assert_eq!(exception.code, "E_COMMON_UNKNOWN_VALUE");
    assert_eq!(
        exception.help.as_deref(),
        Some("Use one of: DAILY, WEEKLY, BIWEEKLY.")
    );
}

#[test]
fn uses_the_same_text_in_json() {
    assert_eq!(json!([Event::Upsert]), json!(["messages.upsert"]));
    assert_eq!(
        serde_json::from_str::<Event>("\"messages.upsert\"").unwrap(),
        Event::Upsert
    );
    assert_eq!(
        serde_json::from_value::<Event>(json!("0")).unwrap(),
        Event::Zero
    );
    assert!(serde_json::from_value::<Event>(json!("Upsert")).is_err());
}

#[test]
fn lists_keys_values_and_entries() {
    assert_eq!(Frequency::keys(), ["Daily", "Weekly", "Biweekly"]);
    assert_eq!(
        Frequency::values(),
        [Frequency::Daily, Frequency::Weekly, Frequency::Biweekly]
    );
    assert_eq!(Frequency::entries()[2], ("Biweekly", Frequency::Biweekly));
}

#[test]
fn reaches_every_value_by_chance() {
    let values: HashSet<_> = (0..500).map(|_| Frequency::random_value()).collect();
    let keys: HashSet<_> = (0..500).map(|_| Frequency::random_key()).collect();

    assert_eq!((values.len(), keys.len()), (3, 3));
}

#[test]
fn has_methods_as_any_rust_enum() {
    assert_eq!(Frequency::Biweekly.to_rfc(1), (Frequency::Weekly, 2));
    assert_eq!(Frequency::Daily.to_rfc(3), (Frequency::Daily, 3));
}

#[test]
fn aligns_as_a_normal_text() {
    assert_eq!(format!("{:<8}|", Frequency::Daily), "DAILY   |");
}

#[test]
fn json_says_which_values_it_accepts() {
    let error = serde_json::from_value::<Frequency>(json!("daily")).unwrap_err();

    assert_eq!(
        error.to_string(),
        "invalid value: string \"daily\", expected one of: DAILY, WEEKLY, BIWEEKLY"
    );
}
