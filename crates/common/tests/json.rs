//! Tests of `Json` and `ObjectBuilder`.

use athenna_common::prelude::*;

#[cfg(test)]
fn keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn finds_every_json_inside_a_text() {
    let text = r#"a text with a json {"text":"hello"} and one more {"hello":"world"}"#;

    assert_eq!(
        Json::get_json(text),
        [r#"{"text":"hello"}"#, r#"{"hello":"world"}"#]
    );
}

/// Node.js returned `{"b":1}` and the broken `{"a":}` for the first text before 5.38.0.
#[test]
fn finds_only_whole_and_valid_objects() {
    assert_eq!(Json::get_json(r#"x {"a":{"b":1}} y"#), [r#"{"a":{"b":1}}"#]);
    assert_eq!(
        Json::get_json(r#"{"a":"}{"} and {"b":"\"}"}"#),
        [r#"{"a":"}{"}"#, r#"{"b":"\"}"}"#]
    );
    assert_eq!(Json::get_json("{not json} {} {"), ["{}"]);
    assert_eq!(Json::get_json(r#"{ never closed {"a":1}"#), [r#"{"a":1}"#]);
    assert_eq!(Json::get_json(r#"é {"á":"ü"} ü"#), [r#"{"á":"ü"}"#]);
    assert!(Json::get_json("").is_empty());
}

/// Each `{` that is never closed, or that is inside a text, was read again until the end.
#[test]
fn a_text_full_of_braces_is_read_fast() {
    let start = std::time::Instant::now();

    assert!(Json::get_json(&r#"{"a":"#.repeat(50_000)).is_empty());
    assert!(Json::get_json(&format!("{{\"{}", r#"{\""#.repeat(50_000))).is_empty());
    assert!(Json::get_json(&r#"{"{"#.repeat(50_000)).is_empty());
    assert_eq!(
        Json::get_json(&format!(r#"{}{{"a":1}}"#, r#"{\""#.repeat(50_000))),
        [r#"{"a":1}"#]
    );
    assert!(start.elapsed() < 1.seconds());
}

#[test]
fn changes_the_keys_to_camel_case() {
    let object = json!({
        "hello_world": "hello world",
        "nested": { "hello_world": "hello world" },
        "array": [{ "hello_world": "hello world" }, { "hello_world": "hello world" }, "hello world"]
    });

    assert_eq!(
        Json::to_camel_case(&object),
        json!({
            "helloWorld": "hello world",
            "nested": { "helloWorld": "hello world" },
            "array": [{ "helloWorld": "hello world" }, { "helloWorld": "hello world" }, "hello world"]
        })
    );
}

#[test]
fn changes_the_keys_to_snake_case() {
    let object = json!({
        "helloWorld": "hello world",
        "nested": { "helloWorld": "hello world" },
        "array": [{ "helloWorld": "hello world" }, "hello world"]
    });

    assert_eq!(
        Json::to_snake_case(&object),
        json!({
            "hello_world": "hello world",
            "nested": { "hello_world": "hello world" },
            "array": [{ "hello_world": "hello world" }, "hello world"]
        })
    );
}

/// The keys of the OAuth of Google, which our projects save in camel case and send back
/// in snake case.
#[test]
fn keys_go_and_come_back() {
    let token = json!({ "access_token": "a", "refresh_token": "r", "expiry_date": 1, "id_token": "i", "token_type": "Bearer", "scope": "s" });
    let camel = Json::to_camel_case(&token);

    assert_eq!(
        keys(&camel),
        [
            "accessToken",
            "refreshToken",
            "expiryDate",
            "idToken",
            "tokenType",
            "scope"
        ]
    );
    assert_eq!(Json::to_snake_case(&camel), token);
}

/// The expected keys came from Node.js, which uses lodash here: a number is a word
/// of its own, and accents are removed. 90,000 different random keys gave the same result.
#[test]
fn keys_change_as_in_node() {
    let keys_of_node = [
        ("address2", "address2", "address_2"),
        ("line_1", "line1", "line_1"),
        ("address_line_1", "addressLine1", "address_line_1"),
        ("userID", "userId", "user_id"),
        ("HTTPServer", "httpServer", "http_server"),
        ("x1User", "x1User", "x_1_user"),
        ("base64Url", "base64Url", "base_64_url"),
        ("OAuth2Token", "oAuth2Token", "o_auth_2_token"),
        ("the1stPlace", "the1stPlace", "the_1st_place"),
        ("descrição", "descricao", "descricao"),
        ("ação_total", "acaoTotal", "acao_total"),
        ("São Paulo", "saoPaulo", "sao_paulo"),
        ("straße", "strasse", "strasse"),
        ("user's name", "usersName", "users_name"),
        ("πValue", "πValue", "π_value"),
        ("😀smile", "😀Smile", "😀_smile"),
        ("__proto_key", "protoKey", "proto_key"),
        ("v1.2.3", "v123", "v_1_2_3"),
    ];

    for (key, camel, snake) in keys_of_node {
        let object = json!({ key: 1 });

        assert_eq!(keys(&Json::to_camel_case(&object)), [camel], "{key}");
        assert_eq!(keys(&Json::to_snake_case(&object)), [snake], "{key}");
    }
}

#[test]
fn the_last_key_wins_when_two_become_the_same() {
    let renamed = Json::to_camel_case(&json!({ "user_id": 1, "userId": 2 }));

    assert_eq!(renamed, json!({ "userId": 2 }));
}

#[test]
fn parses_a_json_text() {
    assert_eq!(
        Json::parse::<Value>("a string that is not a valid JSON"),
        None
    );
    assert_eq!(
        Json::parse::<Value>(r#"{"text":"hello"}"#),
        Some(json!({ "text": "hello" }))
    );

    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct User {
        name: String,
    }

    let user: Option<User> = Json::parse(r#"{"name":"Ana"}"#);

    assert_eq!(
        user,
        Some(User {
            name: "Ana".to_string()
        })
    );
}

#[test]
fn keeps_only_the_fillable_keys() {
    let data = json!({ "hello": "hello", "world": "world", "off": false, "none": null });

    assert_eq!(
        Json::fillable(&data, &["world"]),
        json!({ "world": "world" })
    );
    assert_eq!(
        Json::fillable(&data, &["world", "someNullWord"]),
        json!({ "world": "world" })
    );
    assert_eq!(
        Json::fillable(&data, &["off", "none"]),
        json!({ "off": false })
    );

    let filters = json!({ "page": 0, "active": false, "search": "", "none": null });

    assert_eq!(
        Json::fillable(&filters, &["page", "active", "search", "none", "missing"]),
        json!({ "page": 0, "active": false, "search": "" })
    );
}

#[test]
fn gets_values_by_their_path() {
    let object = json!({ "hello": { "world": { "value": { "hello": "Hello World!" } } } });

    assert_eq!(
        Json::get(&object, "hello.world.value.hello"),
        Some(&json!("Hello World!"))
    );
    assert_eq!(Json::get(&object, "hello.worlld.value.hello"), None);
    assert_eq!(
        Json::get(&object, "hello.worlld").unwrap_or(&json!("Hi World!")),
        "Hi World!"
    );
    assert_eq!(Json::get(&object, ""), Some(&object));
    assert_eq!(
        Json::get(&object, "hello.not-found").unwrap_or(&json!(false)),
        false
    );
}

#[test]
fn paths_with_lists_and_dots_in_keys() {
    let object = json!({ "a": [{ "b": 1 }], "c.d": 2, "e": { "f": null } });

    assert_eq!(Json::get(&object, "a[0].b"), Some(&json!(1)));
    assert_eq!(Json::get(&object, "a.0.b"), Some(&json!(1)));
    assert_eq!(Json::get(&object, "c.d"), Some(&json!(2)));
    assert_eq!(Json::get(&object, "a[1].b"), None);
    assert_eq!(Json::get(&object, "a[x]"), None);

    // A `null` that exists does not take the default.
    assert_eq!(Json::get(&object, "e.f").unwrap_or(&json!(5)), &Value::Null);
}

#[test]
fn sets_values_by_their_path() {
    let mut object = json!({});

    Json::set(&mut object, "hello.world.value.hello", "Hello World!");

    assert_eq!(
        object,
        json!({ "hello": { "world": { "value": { "hello": "Hello World!" } } } })
    );

    Json::set(&mut object, "list.0.name", "Ana");
    Json::set(&mut object, "other[1]", 2);
    Json::set(&mut object, "hello.world", "replaced");

    assert_eq!(object["list"], json!([{ "name": "Ana" }]));
    assert_eq!(object["other"], json!([null, 2]));
    assert_eq!(object["hello"], json!({ "world": "replaced" }));
}

/// A path that came from a request cannot make a list of a billion items.
#[test]
fn a_huge_index_is_ignored() {
    let mut object = json!({ "list": [] });

    Json::set(&mut object, "list.999999999", 1);
    Json::set(&mut object, "list[1000]", 1);

    assert_eq!(object["list"].as_array().unwrap().len(), 1001);

    Json::set(&mut object, "list[5000]", 1);

    assert_eq!(object["list"].as_array().unwrap().len(), 1001);
}

#[test]
fn sorts_the_keys() {
    let object = json!({ "c": "c", "b": "b", "a": "a" });
    let mut nested = object.clone();

    Json::set(&mut nested, "d", object.clone());

    assert_eq!(keys(&object), ["c", "b", "a"]);
    assert_eq!(keys(&Json::sort(&object)), ["a", "b", "c"]);
    assert_eq!(
        keys(&Json::sort(&json!([object.clone(), object.clone()]))[1]),
        ["a", "b", "c"]
    );
    assert_eq!(keys(&Json::sort(&nested)), ["a", "b", "c", "d"]);
    assert_eq!(keys(&Json::sort(&nested)["d"]), ["a", "b", "c"]);
}

#[test]
fn omits_and_picks_keys() {
    let object = json!({ "name": "Ana", "age": 30 });
    let users = json!({ "users": [{ "name": "Ana", "age": 30 }] });

    assert_eq!(Json::omit(&object, &["age"]), json!({ "name": "Ana" }));
    assert_eq!(Json::pick(&object, &["age"]), json!({ "age": 30 }));
    assert_eq!(
        Json::pick(&users, &["users[0].name"]),
        json!({ "users": [{ "name": "Ana" }] })
    );
    assert_eq!(
        Json::omit(&users, &["users[0].name"]),
        json!({ "users": [{ "age": 30 }] })
    );
    assert_eq!(Json::pick(&object, &["missing"]), json!({}));
}

/// `serde_json` would move the last key to the place of the removed one.
#[test]
fn omitting_keeps_the_order_of_the_other_keys() {
    let object = json!({ "a": 1, "b": 2, "c": 3, "d": 4 });

    assert_eq!(keys(&Json::omit(&object, &["a"])), ["b", "c", "d"]);
}

#[test]
fn compares_values() {
    let object = json!({ "hello": "world" });
    let deep = json!({ "hello": { "hello": "world" } });

    assert!(Json::is_equal(&object, &object));
    assert!(Json::is_equal(&deep, &deep));
    assert!(Json::is_equal(&json!([object.clone()]), &json!([object])));
    assert!(Json::is_equal(
        &json!({ "a": 20, "b": 1 }),
        &json!({ "b": 1.0, "a": 20.0 })
    ));
    assert!(!Json::is_equal(&json!(u64::MAX), &json!(u64::MAX - 1)));
    assert!(!Json::is_equal(&json!(-1), &json!(u64::MAX)));
    assert!(!Json::is_equal(&json!("1"), &json!(1)));
}

#[test]
fn finds_what_changed() {
    assert_eq!(
        Json::diff(&json!({ "a": "a" }), &json!({ "a": "a" })),
        json!({})
    );
    assert_eq!(
        Json::diff(&json!({ "a": "a" }), &json!({ "a": "b" })),
        json!({ "a": "b" })
    );
    assert_eq!(
        Json::diff(&json!({ "a": 1, "b": 2 }), &json!({ "a": 1 })),
        json!({ "b": null })
    );
    assert_eq!(
        Json::diff(&json!({ "a": [1] }), &json!({ "a": [1, 2] })),
        json!({ "a": [1, 2] })
    );
    assert_eq!(Json::diff(&json!(1), &json!(2)), json!(2));
    assert_eq!(
        Json::diff(
            &json!({ "a": { "b": 1, "c": 1 } }),
            &json!({ "a": { "b": 1, "c": 2 } })
        ),
        json!({ "a": { "c": 2 } })
    );
}

fn sample_user() -> ObjectBuilder {
    let mut builder = Json::builder();

    builder
        .set("name", "Ana Lima")
        .set("email", "ana@example.com")
        .set("age", 30)
        .set("details.pet.kind", "dog")
        .set("details.pet.name", "Rex")
        .set("details.favoriteColor", "green")
        .set("details.job", "Teacher")
        .set("createdAt", "2020-01-01T00:00:00.000Z")
        .set("deletedAt", None::<String>)
        .set_or("withDefault", None::<String>, "Hello");

    builder
}

#[test]
fn builds_objects() {
    assert_eq!(
        sample_user().object(),
        &json!({
            "name": "Ana Lima",
            "email": "ana@example.com",
            "age": 30,
            "details": {
                "pet": { "kind": "dog", "name": "Rex" },
                "favoriteColor": "green",
                "job": "Teacher"
            },
            "createdAt": "2020-01-01T00:00:00.000Z",
            "deletedAt": null,
            "withDefault": "Hello"
        })
    );
}

#[test]
fn builds_objects_with_a_default_and_without_null() {
    let mut ignores = Json::builder();

    ignores
        .ignore_null()
        .set("name", None::<String>)
        .set("age", 0)
        .default_value("Global")
        .set("email", None::<String>)
        .set_or("createdAt", None::<String>, "2020-01-01T00:00:00.000Z");

    assert_eq!(
        ignores.object(),
        &json!({ "age": 0, "email": "Global", "createdAt": "2020-01-01T00:00:00.000Z" })
    );
}

#[test]
fn gets_and_checks_values_of_the_builder() {
    let builder = sample_user();
    let date = json!("2021-06-15T00:00:00.000Z");

    assert_eq!(builder.get("details.pet.name"), Some(&json!("Rex")));
    assert_eq!(builder.get("deletedAt").unwrap_or(&date), &Value::Null);
    assert_eq!(builder.get("deletedAt.notFound").unwrap_or(&date), &date);

    assert!(builder.exists_all(&["name", "details.pet", "details.pet.name"]));
    assert!(!builder.not_exists_all(&["name", "details.pet", "details.pet.name"]));
    assert!(builder.not_exists_all(&["name", "deletedAt"]));
    assert!(builder.is("details.pet.name", ["FAKE1", "FAKE2", "Rex"]));
    assert!(!builder.is("details.pet.name", ["FAKE1", "FAKE2", "FAKE3"]));
    assert!(!builder.is_not("details.pet.name", ["FAKE1", "Rex"]));
    assert!(builder.is_not("details.pet.name", ["FAKE1", "FAKE2"]));
    assert!(builder.is("age", [30.0]));
}

#[test]
fn a_value_put_in_the_builder_is_a_copy() {
    let mut user = json!({ "name": "Bia" });
    let mut builder = Json::builder();

    builder.set("user", user.clone());
    user["name"] = json!("Ana");

    assert_eq!(builder.get("user.name"), Some(&json!("Bia")));
}

#[test]
fn sets_the_whole_object_and_lists_it() {
    let mut builder = Json::builder();

    builder.set_object(json!({ "name": "Ana", "email": "ana@example.com", "age": 30 }));

    assert_eq!(builder.keys().collect::<Vec<_>>(), ["name", "email", "age"]);
    assert_eq!(
        builder.values().collect::<Vec<_>>(),
        [&json!("Ana"), &json!("ana@example.com"), &json!(30)]
    );
    assert_eq!(
        builder
            .entries()
            .map(|(key, value)| (key.to_uppercase(), value.clone()))
            .collect::<Vec<_>>(),
        [
            ("NAME".to_string(), json!("Ana")),
            ("EMAIL".to_string(), json!("ana@example.com")),
            ("AGE".to_string(), json!(30))
        ]
    );
    assert_eq!(
        builder.keys().map(str::to_uppercase).collect::<Vec<_>>(),
        ["NAME", "EMAIL", "AGE"]
    );
}

#[test]
fn omits_picks_and_deletes_in_the_builder() {
    let mut builder = Parser::object_to_builder(
        json!({ "name": "Ana", "age": 30, "users": [{ "name": "Ana", "age": 30 }] }),
    );

    assert_eq!(builder.pick(&["name"]), json!({ "name": "Ana" }));
    assert_eq!(builder.omit(&["name", "users"]), json!({ "age": 30 }));
    assert_eq!(
        builder.pick(&["users[0].name"]),
        json!({ "users": [{ "name": "Ana" }] })
    );

    builder
        .delete("users[0].age")
        .delete("name")
        .delete("missing.key");

    assert_eq!(
        builder.object(),
        &json!({ "age": 30, "users": [{ "name": "Ana" }] })
    );
}

#[test]
fn makes_builders_from_objects() {
    let builders = Parser::array_object_to_array_builder(vec![
        json!({ "hello": "world" }),
        json!({ "hello": "world" }),
    ]);

    assert_eq!(builders[0].object(), &json!({ "hello": "world" }));
    assert_eq!(builders.len(), 2);
}

#[test]
fn zero_and_false_exist_in_the_builder() {
    let mut builder = Json::builder();

    builder
        .set("count", 0)
        .set("active", false)
        .set("deletedAt", Value::Null);

    assert!(builder.exists("count"));
    assert!(builder.exists_all(&["count", "active"]));
    assert!(builder.not_exists("deletedAt"));
    assert!(builder.not_exists("missing"));
    assert!(builder.delete("count").not_exists("count"));
    assert_eq!(
        builder.object(),
        &json!({ "active": false, "deletedAt": null })
    );
}

#[test]
fn the_default_value_does_not_make_a_key_exist() {
    let mut builder = Json::builder();

    builder.default_value("default").set("name", "Ana");

    assert!(builder.exists("name"));
    assert!(!builder.exists("missing"));
}

#[test]
fn deletes_keys_inside_objects_and_lists() {
    let mut user = Json::builder();
    let mut users = Json::builder();

    user.set("user.name", "Ana")
        .set("user.age", 30)
        .delete("user.age");
    users
        .set("users", json!([{ "name": "Ana", "age": 30 }]))
        .delete("users[0].age")
        .delete("missing.key");

    assert_eq!(user.object(), &json!({ "user": { "name": "Ana" } }));
    assert_eq!(users.object(), &json!({ "users": [{ "name": "Ana" }] }));
}
