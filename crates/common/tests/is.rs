//! Based on `IsTest` of the Node.js version.

use std::collections::HashMap;

use athenna_common::prelude::*;

fn check(is_valid: fn(&str) -> bool, valid: &[&str], invalid: &[&str]) {
    valid
        .iter()
        .for_each(|text| assert!(is_valid(text), "`{text}` should be valid"));
    invalid
        .iter()
        .for_each(|text| assert!(!is_valid(text), "`{text}` should not be valid"));
}

#[test]
fn uuid() {
    check(
        Is::uuid,
        &[
            "50bc9524-c4b3-11ec-9d64-0242ac120002",
            "50BC9524-C4B3-11EC-9D64-0242AC120002",
        ],
        &[
            "",
            " ",
            "ath::50bc9524-c4b3-11ec-9d64-0242ac120002",
            "{50bc9524-c4b3-11ec-9d64-0242ac120002}",
            "urn:uuid:50bc9524-c4b3-11ec-9d64-0242ac120002",
            "50bc9524c4b311ec9d640242ac120002",
            "50bc9524-c4b3-11ec-9d64-0242ac12000z",
        ],
    );
}

#[test]
fn ulid() {
    check(
        Is::ulid,
        &["01ARZ3NDEKTSV4RRFFQ69G5FAV"],
        &[
            "",
            "01arz3ndektsv4rrffq69g5fav",
            "01ARZ3NDEKTSV4RRFFQ69G5FA",
            "ZZZZZZZZZZZZZZZZZZZZZZZZZZ",
        ],
    );
}

#[test]
fn json() {
    check(
        Is::json,
        &["[]", "{}", r#"{"hello":"world"}"#, "1"],
        &["", "Hello", "{", "{} {}"],
    );
}

#[test]
fn ip() {
    check(
        Is::ip,
        &[
            "127.0.0.1",
            "http://127.0.0.1",
            "https://127.0.0.1:1335",
            "http://10.0.0.1/users",
            "::1",
            "2001:db8::1",
            "[::1]:3000",
            "http://[2001:db8::1]:3000/users",
            "http://[::1]",
        ],
        &[
            "",
            " ",
            "http://localhost:3000",
            "256.0.0.1",
            "127.0.0.1:99999",
            "2001:db8::zz",
            "[127.0.0.1]",
            "[127.0.0.1",
        ],
    );
}

#[test]
fn cep() {
    check(
        Is::cep,
        &["43710-130", "43710130", "43.710-130"],
        &[
            "",
            "0",
            "00000-000",
            "4371-0130",
            "43710 130",
            "43710-1300",
            "4371013a",
        ],
    );
}

#[test]
fn cpf() {
    check(
        Is::cpf,
        &[
            "529.461.090-62",
            "52946109062",
            "529.982.247-25",
            "529982247-25",
        ],
        &[
            "",
            "0",
            "111.111.111-11",
            "529.461.090-63",
            "5294610906",
            " 52946109062",
            "529-461-090.62",
        ],
    );
}

#[test]
fn cnpj() {
    check(
        Is::cnpj,
        &[
            "31.017.771/0001-15",
            "23984398000143",
            "11222333000181",
            // The example that the Brazilian government published for the new format.
            "12.ABC.345/01DE-35",
            "12abc34501de35",
        ],
        &[
            "",
            "0",
            "00.000.000/0000-00",
            "31.017.771/0001-16",
            "12.ABC.345/01DE-36",
            "12.ABC.345/01DE-3A",
            "11222333000181 ",
            "12.ÁBC.345/01DE-35",
        ],
    );
}

#[test]
fn css_path() {
    check(
        Is::css_path,
        &[
            "app.css",
            "app.less",
            "app.sass",
            "app.scss",
            "app.styl",
            "app.stylus",
            "app.pcss",
            "app.postcss",
            "app.css?v=1",
        ],
        &["app.js", "css", "app.css.js", ""],
    );
}

#[test]
fn presence() {
    struct NotEvenCloneable;

    assert!(Is::defined(&Some(NotEvenCloneable)));
    assert!(Is::null(&None::<NotEvenCloneable>));
    assert!(Is::undefined(&None::<u8>) && !Is::undefined(&Some(1)));
    assert!(Is::null(&json!(null)) && Is::null(&json!({})["name"]));
    assert!(!Is::null(&json!(0)) && !Is::null(&json!("")));
}

#[test]
fn empty() {
    assert!(Is::empty("") && Is::empty(" ") && !Is::empty("hello"));
    assert!(Is::empty(&String::new()));
    assert!(Is::empty(&Vec::<u8>::new()) && !Is::empty(&vec![None::<u8>]));
    assert!(Is::empty(&HashMap::<String, u8>::new()));
    assert!(Is::empty(&None::<String>) && Is::empty(&Some(" ")) && !Is::empty(&Some("a")));

    for value in [
        json!(null),
        json!(0),
        json!(0.0),
        json!(false),
        json!(""),
        json!([]),
        json!({}),
    ] {
        assert!(Is::empty(&value), "{value}");
    }

    for value in [
        json!(1),
        json!(true),
        json!("hello"),
        json!([null]),
        json!({ "a": null }),
    ] {
        assert!(!Is::empty(&value), "{value}");
    }
}

#[test]
fn types_of_a_json_value() {
    type Check = (&'static str, fn(&Value) -> bool);

    let checks: [Check; 5] = [
        ("boolean", Is::boolean),
        ("number", Is::number),
        ("string", Is::string),
        ("array", Is::array),
        ("object", Is::object),
    ];

    for value in [
        json!(null),
        json!(true),
        json!(-10),
        json!(""),
        json!([""]),
        json!({}),
    ] {
        for (kind, is_kind) in checks {
            assert_eq!(
                is_kind(&value),
                Is::kind_of(&value) == kind,
                "{value} as {kind}"
            );
        }
    }
}

#[test]
fn numbers_with_and_without_decimals() {
    for value in [json!(0), json!(-10), json!(u64::MAX), json!(10.0)] {
        assert!(Is::integer(&value) && !Is::float(&value), "{value}");
    }

    assert!(Is::float(&json!(10.5)) && !Is::integer(&json!(10.5)));
    assert!(!Is::float(&json!("10.5")) && !Is::integer(&json!("10")));
}

#[test]
fn array_of_objects() {
    assert!(Is::array_of_objects(&json!([{}, { "a": 1 }])));
    assert!(!Is::array_of_objects(&json!([])) && !Is::array_of_objects(&json!([{}, 1])));
}
