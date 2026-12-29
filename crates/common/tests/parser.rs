//! Tests of `Parser`, except the time, which is in `time.rs`.

use athenna_common::prelude::*;

#[test]
fn path_to_mime() {
    assert_eq!(Parser::path_to_mime("avatars/user.png"), Some("image/png"));
    assert_eq!(Parser::path_to_mime("file.json"), Some("application/json"));
    assert_eq!(Parser::path_to_mime("no-extension"), None);
    assert_eq!(
        Parser::path_to_mime("no-extension").unwrap_or("application/octet-stream"),
        "application/octet-stream"
    );
}

#[test]
fn string_to_number_and_string_to_array() {
    assert_eq!(Parser::string_to_number("1").unwrap(), 1);
    assert_eq!(
        Parser::string_to_number("100.000,000000").unwrap(),
        100_000_000_000
    );
    assert_eq!(
        Parser::string_to_array("hello, peopleee", ","),
        ["hello", "peopleee"]
    );

    let error = Parser::string_to_number("not-a-number").unwrap_err();

    assert_eq!(
        error,
        CommonError::InvalidNumber("not-a-number".to_string())
    );
}

use athenna_common::CommonError;

#[test]
fn array_to_string() {
    let empty: [&str; 0] = [];

    assert_eq!(Parser::array_to_string(&empty), "");
    assert_eq!(Parser::array_to_string(&[""]), "");
    assert_eq!(Parser::array_to_string(&["1", "2"]), "1 and 2");
    assert_eq!(
        Parser::array_to_string(&["1", "2", "3", "4"]),
        "1, 2, 3 and 4"
    );
    assert_eq!(
        Parser::array_to_string_with(&["1", "2", "3", "4", "5", "6"], "|", "|"),
        "1|2|3|4|5|6"
    );
    assert_eq!(Parser::array_to_string_with(&["1", "2"], ", ", "-"), "1-2");
    assert_eq!(
        Parser::array_to_string_with(
            &[String::from("a"), String::from("b"), String::from("c")],
            ", ",
            " e "
        ),
        "a, b e c"
    );
}

#[test]
fn json_to_form_data_and_back() {
    let form = Parser::json_to_form_data(&json!({ "name": "Ana", "email": "ana@example.com" }));

    assert_eq!(form, "name=Ana&email=ana%40example.com");
    assert_eq!(
        Parser::form_data_to_json(&format!("?{form}")),
        json!({ "name": "Ana", "email": "ana@example.com" })
    );
}

#[test]
fn form_data_edge_cases() {
    let form =
        Parser::json_to_form_data(&json!({ "a b": "c&d=e", "n": 1, "none": null, "list": [1, 2] }));

    assert_eq!(form, "a%20b=c%26d%3De&n=1&none=&list=%5B1%2C2%5D");
    assert_eq!(
        Parser::form_data_to_json(&form),
        json!({ "a b": "c&d=e", "n": "1", "none": "", "list": "[1,2]" })
    );
    assert_eq!(
        Parser::form_data_to_json("a+b=c+d&flag&&x=%"),
        json!({ "a b": "c d", "flag": "", "x": "%" })
    );
    assert_eq!(
        Parser::form_data_to_json("name=Ana+Lima&flag"),
        json!({ "name": "Ana Lima", "flag": "" })
    );
    assert_eq!(
        Parser::form_data_to_json("sum=1%2B1&token=a=b&&"),
        json!({ "sum": "1+1", "token": "a=b" })
    );
    assert_eq!(Parser::form_data_to_json(""), json!({}));
    assert_eq!(Parser::json_to_form_data(&json!("text")), "");
}

#[test]
fn link_to_href_escapes_the_text() {
    let text = "one link - https://a.com and other https://b.com/?x=1&y=\"2\"";

    assert_eq!(
        Parser::link_to_href(text),
        "one link - <a href=\"https://a.com\">https://a.com</a> and other \
         <a href=\"https://b.com/?x=1&amp;y=&quot;2&quot;\">https://b.com/?x=1&amp;y=&quot;2&quot;</a>"
    );
    assert_eq!(
        Parser::link_to_href("<script>alert(1)</script>"),
        "&lt;script&gt;alert(1)&lt;/script&gt;"
    );
    assert_eq!(
        Parser::link_to_href("javascript:alert(1)"),
        "javascript:alert(1)"
    );
    assert_eq!(
        Parser::link_to_href("<script>alert(1)</script> https://athenna.io"),
        "&lt;script&gt;alert(1)&lt;/script&gt; \
         <a href=\"https://athenna.io\">https://athenna.io</a>"
    );
    assert_eq!(
        Parser::link_to_href("https://example.com/\"onmouseover=\"alert(1)"),
        "<a href=\"https://example.com/&quot;onmouseover=&quot;alert(1)\">\
         https://example.com/&quot;onmouseover=&quot;alert(1)</a>"
    );
    assert_eq!(
        Parser::link_to_href("https://example.com/?a=1&b=2"),
        "<a href=\"https://example.com/?a=1&amp;b=2\">https://example.com/?a=1&amp;b=2</a>"
    );
}

#[test]
fn size_to_byte_and_back() {
    for (bytes, size) in [
        (1024, "1KB"),
        (1_048_576, "1MB"),
        (1_073_741_824, "1GB"),
        (1_099_511_627_776, "1TB"),
        (1_125_899_906_842_624, "1PB"),
    ] {
        assert_eq!(Parser::size_to_byte(bytes), size);
        assert_eq!(Parser::byte_to_size(size).unwrap(), bytes);
    }
}

/// The expected values came from the `bytes` library, used by Node.js.
#[test]
fn sizes_as_node_writes_them() {
    let cases = [
        (0, "0B"),
        (1, "1B"),
        (512, "512B"),
        (1023, "1023B"),
        (1536, "1.5KB"),
        (1500, "1.46KB"),
        (1152, "1.13KB"),
        (10240, "10KB"),
        (1_048_575, "1024KB"),
        (1_572_864, "1.5MB"),
        (123_456_789, "117.74MB"),
        (1 << 60, "1024PB"),
    ];

    for (bytes, size) in cases {
        assert_eq!(Parser::size_to_byte(bytes), size, "{bytes}");
    }

    for (text, bytes) in [
        ("1kb", 1024),
        ("1 KB", 1024),
        ("1.5 mb", 1_572_864),
        ("10", 10),
        ("10b", 10),
        ("1.2345KB", 1264),
        (" 2GB ", 2_147_483_648),
    ] {
        assert_eq!(Parser::byte_to_size(text).unwrap(), bytes, "{text}");
    }
}

/// Node.js read these as 1, 2 or `null` bytes before 5.38.0. A size is never negative,
/// so `-1KB` is an error too, where Node.js returns `-1024`.
#[test]
fn texts_that_are_not_a_size() {
    for text in [
        "",
        "x",
        "NaN",
        "1KiB",
        "1EB",
        "-1KB",
        "1e3",
        "KB",
        ".5KB",
        "5.KB",
        "1.2.3KB",
        "99999999999PB",
    ] {
        assert!(Parser::byte_to_size(text).is_err(), "{text}");
    }
}

#[test]
fn status_code_to_reason_and_back() {
    assert_eq!(Parser::status_code_to_reason(200).as_deref(), Some("OK"));
    assert_eq!(
        Parser::status_code_to_reason(201).as_deref(),
        Some("CREATED")
    );
    assert_eq!(
        Parser::status_code_to_reason(401).as_deref(),
        Some("UNAUTHORIZED")
    );
    assert_eq!(
        Parser::status_code_to_reason(500).as_deref(),
        Some("INTERNAL_SERVER_ERROR")
    );
    assert_eq!(Parser::status_code_to_reason(299), None);

    assert_eq!(Parser::reason_to_status_code("ok"), Some(200));
    assert_eq!(Parser::reason_to_status_code("Created"), Some(201));
    assert_eq!(Parser::reason_to_status_code("unauthorized"), Some(401));
    assert_eq!(
        Parser::reason_to_status_code("INTERNAL_SERVER_ERROR"),
        Some(500)
    );
    assert_eq!(Parser::reason_to_status_code("nothing"), None);
    assert_eq!(
        Parser::status_code_to_reason(413).as_deref(),
        Some("PAYLOAD_TOO_LARGE")
    );
    assert_eq!(
        Parser::reason_to_status_code("Request Entity Too Large"),
        Some(413)
    );
    assert_eq!(
        Parser::reason_to_status_code("moved_temporarily"),
        Some(302)
    );

    // The ones that Node.js cannot read back.
    for (reason, status) in [
        ("MULTI_STATUS", 207),
        ("I_M_A_TEAPOT", 418),
        ("REQUEST_URI_TOO_LONG", 414),
        ("HTTP_VERSION_NOT_SUPPORTED", 505),
    ] {
        assert_eq!(Parser::reason_to_status_code(reason), Some(status));
    }

    assert_eq!(
        Parser::status_code_to_reason(418).as_deref(),
        Some("I_M_A_TEAPOT")
    );
    assert_eq!(Parser::status_code_to_reason(419), None);
}

#[test]
fn every_reason_is_read_back() {
    let statuses: Vec<u16> = (100..600)
        .filter(|status| Parser::status_code_to_reason(*status).is_some())
        .collect();

    assert!(statuses.len() > 50);

    for status in statuses {
        let reason = Parser::status_code_to_reason(status).unwrap();

        assert_eq!(
            Parser::reason_to_status_code(&reason),
            Some(status),
            "{reason}"
        );
    }
}

#[test]
fn database_url_with_everything() {
    let url =
        "postgresql://postgres:root@127.0.0.1:5432/postgres?paramOne=1&paramTwo=2&paramThree=3";
    let connection = Parser::db_url_to_connection_obj(url).unwrap();

    assert_eq!(connection.protocol, "postgresql");
    assert_eq!(connection.user.as_deref(), Some("postgres"));
    assert_eq!(connection.password.as_ref().unwrap().expose(), "root");
    assert_eq!(connection.hosts, ["127.0.0.1"]);
    assert_eq!(connection.port, Some(5432));
    assert_eq!(connection.database, "postgres");
    assert_eq!(
        Value::Object(connection.options.clone()),
        json!({ "paramOne": "1", "paramTwo": "2", "paramThree": "3" })
    );
    assert_eq!(Parser::connection_obj_to_db_url(&connection), url);
}

#[test]
fn database_urls_without_some_parts() {
    for url in [
        "postgresql://root:root@127.0.0.1:5432/postgres",
        "postgresql://127.0.0.1/postgres?options=10&test=10",
        "postgresql://127.0.0.1/postgres",
        "mysql://app@db/app",
        "redis://localhost:6379",
        "redis://:secret@localhost:6379/0",
        "mongodb+srv://app:secret@cluster.example.com/?retryWrites=true",
    ] {
        let connection = Parser::db_url_to_connection_obj(url).unwrap();

        assert_eq!(Parser::connection_obj_to_db_url(&connection), url);
    }

    let connection = Parser::db_url_to_connection_obj("postgresql://127.0.0.1/postgres").unwrap();

    assert_eq!((connection.user, connection.port), (None, None));
    assert!(connection.password.is_none() && connection.options.is_empty());

    let redis = Parser::db_url_to_connection_obj("redis://:secret@localhost:6379/").unwrap();

    assert_eq!((redis.user, redis.database.as_str()), (None, ""));
    assert_eq!(redis.password.unwrap().expose(), "secret");
}

#[test]
fn database_names_with_symbols() {
    let connection = Parser::db_url_to_connection_obj("postgresql://h/my%20app").unwrap();

    assert_eq!(connection.database, "my app");
    assert_eq!(
        Parser::connection_obj_to_db_url(&connection),
        "postgresql://h/my%20app"
    );
}

#[test]
fn database_url_of_a_cluster() {
    let url = "postgresql://postgres:root@127.0.0.1:5432,127.0.0.1:5433,127.0.0.1:5434/postgres";
    let connection = Parser::db_url_to_connection_obj(url).unwrap();

    assert_eq!(
        connection.hosts,
        ["127.0.0.1:5432", "127.0.0.1:5433", "127.0.0.1:5434"]
    );
    assert_eq!(connection.port, None);
    assert_eq!(Parser::connection_obj_to_db_url(&connection), url);
}

/// Before 5.38.0, Node.js split `p@ss:w0rd` in the wrong place and kept `%40` as it is.
#[test]
fn database_url_with_symbols_in_the_password() {
    let url = "postgresql://app:p%40ss%3Aw0rd%2F@[::1]:5432/app";
    let connection = Parser::db_url_to_connection_obj(url).unwrap();

    assert_eq!(connection.password.as_ref().unwrap().expose(), "p@ss:w0rd/");
    assert_eq!(connection.hosts, ["[::1]"]);
    assert_eq!(connection.port, Some(5432));
    assert_eq!(Parser::connection_obj_to_db_url(&connection), url);
    assert!(!format!("{connection:?}").contains("p@ss"));
}

/// The credentials end at the last `@` before the options, as in Node.js.
#[test]
fn the_user_and_the_password_are_read_until_the_last_at_sign() {
    let auth = |url: &str| {
        let connection = Parser::db_url_to_connection_obj(url).unwrap();
        let password = connection
            .password
            .map(|password| password.expose().clone());

        (connection.user, password, connection.hosts)
    };
    let some = |text: &str| Some(text.to_string());

    for (url, user, password) in [
        (
            "postgresql://app:pa:ss@localhost:5432/app",
            some("app"),
            some("pa:ss"),
        ),
        (
            "postgresql://a%3Ab:p%40ss%2F@localhost:5432/app",
            some("a:b"),
            some("p@ss/"),
        ),
        (
            "postgresql://app:p@s/s@localhost:5432/app",
            some("app"),
            some("p@s/s"),
        ),
        (
            "postgresql://app:100%@localhost:5432/app",
            some("app"),
            some("100%"),
        ),
        (
            "postgresql://localhost:5432/app?email=ana@example.com",
            None,
            None,
        ),
        ("mysql://app@localhost/app", some("app"), None),
        ("redis://:secret@localhost:6379/0", None, some("secret")),
    ] {
        assert_eq!(
            auth(url),
            (user, password, vec!["localhost".to_string()]),
            "{url}"
        );
    }

    let email =
        Parser::db_url_to_connection_obj("postgresql://localhost:5432/app?email=ana@example.com")
            .unwrap();

    assert_eq!((email.port, email.database.as_str()), (Some(5432), "app"));
    assert_eq!(email.options["email"], "ana@example.com");
}

#[test]
fn the_user_and_the_password_are_encoded_in_the_url() {
    let redis = |user: Option<&str>, password: Option<&str>, database: &str| ConnectionObject {
        protocol: "redis".to_string(),
        user: user.map(String::from),
        password: password.map(|password| Secret::new(password.to_string())),
        hosts: vec!["localhost".to_string()],
        port: Some(6379),
        database: database.to_string(),
        ..ConnectionObject::default()
    };
    let url = Parser::connection_obj_to_db_url(&redis(Some("a:b"), Some("p@ss:w0rd/"), "0"));
    let back = Parser::db_url_to_connection_obj(&url).unwrap();

    assert_eq!(
        Parser::connection_obj_to_db_url(&redis(None, Some("secret"), "0")),
        "redis://:secret@localhost:6379/0"
    );
    assert_eq!(
        Parser::connection_obj_to_db_url(&redis(Some("app"), None, "0")),
        "redis://app@localhost:6379/0"
    );
    // Node.js writes `redis://localhost:6379/`. Without the `/`, the URL is read back the same.
    assert_eq!(
        Parser::connection_obj_to_db_url(&redis(None, None, "")),
        "redis://localhost:6379"
    );
    assert_eq!(url, "redis://a%3Ab:p%40ss%3Aw0rd%2F@localhost:6379/0");
    assert_eq!(back.user.as_deref(), Some("a:b"));
    assert_eq!(back.password.unwrap().expose(), "p@ss:w0rd/");
}

#[test]
fn wrong_database_urls_never_show_the_password() {
    for url in [
        "",
        "app:secret@localhost",
        "postgresql",
        "://host/db",
        "postgresql://user:secret@host:99999",
        "postgresql://user:secret@host:99999/db",
        "postgresql://user:secret@/db",
        "postgresql://user:secret@host:port/db",
    ] {
        let error = Exception::from(Parser::db_url_to_connection_obj(url).unwrap_err());

        assert!(
            !error.to_log().to_string().contains("secret")
                && !format!("{error:?}").contains("secret"),
            "{url}"
        );
        assert_eq!(error.code, "E_COMMON_INVALID_DATABASE_URL");
    }
}

#[test]
fn objects_to_base64_and_back() {
    let full = json!({ "hello": "world", "foo": null, "baz": {}, "qux": [], "quux": "" });
    let empty = json!({ "foo": null, "baz": {}, "qux": [] });

    assert_eq!(
        Parser::object_to_base64(&json!({ "hello": "world" })).unwrap(),
        "eyJoZWxsbyI6IndvcmxkIn0="
    );
    assert_eq!(
        Parser::object_to_base64_or_none(&full).unwrap().as_deref(),
        Some("eyJoZWxsbyI6IndvcmxkIn0=")
    );
    assert_eq!(Parser::object_to_base64_or_none(&empty).unwrap(), None);
    assert_eq!(
        Parser::base64_to_object::<Value>("eyJoZWxsbyI6IndvcmxkIn0=").unwrap(),
        json!({ "hello": "world" })
    );

    assert_eq!(
        Parser::object_to_base64_url(&json!({ "hello": "world" })).unwrap(),
        "eyJoZWxsbyI6IndvcmxkIn0"
    );
    assert_eq!(
        Parser::object_to_base64_url_or_none(&full)
            .unwrap()
            .as_deref(),
        Some("eyJoZWxsbyI6IndvcmxkIn0")
    );
    assert_eq!(Parser::object_to_base64_url_or_none(&empty).unwrap(), None);
    assert_eq!(
        Parser::base64_url_to_object::<Value>("eyJoZWxsbyI6IndvcmxkIn0").unwrap(),
        json!({ "hello": "world" })
    );
}

/// A cursor comes from the address, so anyone can change it.
#[test]
fn base64_from_outside_is_checked() {
    #[derive(serde::Deserialize)]
    struct Cursor {
        #[allow(dead_code)]
        page: u64,
    }

    assert_eq!(
        Parser::base64_url_to_object::<Value>("not base64!").unwrap_err(),
        CommonError::InvalidBase64
    );
    assert!(Parser::base64_url_to_object::<Value>("bm90IGpzb24").is_err());
    assert!(Parser::base64_url_to_object::<Cursor>("eyJwYWdlIjoiLTEifQ").is_err());
    assert!(Parser::base64_url_to_object::<Cursor>("eyJwYWdlIjoyfQ==").is_ok());
}

#[test]
fn json_to_html() {
    let script = HtmlElement::new("script")
        .attribute("type", "module")
        .attribute("async", true)
        .attribute("defer", false)
        .attribute("nonce", Value::Null)
        .attribute("data-n", 1)
        .child("console.log(1)");

    assert_eq!(
        Parser::json_to_html(&script),
        "<script type=\"module\" async data-n=\"1\">console.log(1)</script>"
    );
    assert_eq!(
        Parser::json_to_html(&HtmlElement::new("link").attribute("href", "/a.css")),
        "<link href=\"/a.css\" />"
    );
    assert_eq!(
        Parser::json_to_html(&HtmlElement::new("div").child("a").child("b")),
        "<div>a\nb</div>"
    );

    // Before 5.38.0, Node.js left out `0` and `""`, but `alt=""` means an image with no text.
    let meta = HtmlElement::new("meta")
        .attribute("content", "")
        .attribute("n", 0)
        .attribute("ok", true);

    assert_eq!(
        Parser::json_to_html(&meta),
        "<meta content=\"\" n=\"0\" ok />"
    );
    assert_eq!(Parser::json_to_html(&HtmlElement::new("WBR")), "<WBR />");
}

/// The cases of the test of Node.js.
#[test]
fn json_to_html_as_node_writes_it() {
    let image = HtmlElement::new("img")
        .attribute("src", "/a.png")
        .attribute("alt", "")
        .attribute("width", 0);
    let paragraph = HtmlElement::new("p")
        .attribute("a\"> <b/='", "&'")
        .attribute("@click", "go");

    assert_eq!(
        Parser::json_to_html(&image),
        "<img src=\"/a.png\" alt=\"\" width=\"0\" />"
    );
    assert_eq!(
        Parser::json_to_html(&HtmlElement::new("div").child("<b>a</b>").child("b")),
        "<div><b>a</b>\nb</div>"
    );
    assert_eq!(
        Parser::json_to_html(&paragraph),
        "<p ab=\"&amp;&#39;\" @click=\"go\"></p>"
    );
}

/// Before 5.38.0, Node.js wrote the values as they are, so a value from a user could add a
/// script.
#[test]
fn json_to_html_escapes_the_values() {
    let element = HtmlElement::new("img")
        .attribute("alt", "\"><script>alert(1)</script>")
        .attribute("on\"x", 1);

    assert_eq!(
        Parser::json_to_html(&element),
        "<img alt=\"&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;\" onx=\"1\" />"
    );
}

#[cfg(feature = "yaml")]
#[test]
fn yaml() {
    assert_eq!(
        Parser::object_to_yaml_string(&json!({ "hello": "world" })).unwrap(),
        "hello: world\n"
    );
    assert_eq!(
        Parser::yaml_string_to_object::<Value>("version: 3").unwrap(),
        json!({ "version": 3 })
    );
    assert_eq!(
        Parser::yaml_string_to_object::<Value>("text: '123'").unwrap(),
        json!({ "text": "123" })
    );

    let error = Parser::yaml_string_to_object::<Value>("a: [").unwrap_err();

    assert!(matches!(
        error,
        CommonError::InvalidData { format: "YAML", .. }
    ));
}

/// Aliases inside aliases would grow to billions of items.
#[cfg(feature = "yaml")]
#[test]
fn yaml_that_would_use_all_the_memory_is_refused() {
    let levels = ["a: &a [x,x,x,x,x,x,x,x,x]"]
        .into_iter()
        .map(String::from)
        .chain((b'b'..=b'i').map(|name| {
            let before = (name - 1) as char;
            let list = vec![format!("*{before}"); 9].join(",");

            format!("{}: &{} [{list}]", name as char, name as char)
        }))
        .collect::<Vec<_>>()
        .join("\n");

    assert!(Parser::yaml_string_to_object::<Value>(&levels).is_err());
}

#[cfg(feature = "csv")]
#[test]
fn array_to_csv() {
    let csv = |value: Value| Parser::array_to_csv(&value).unwrap();

    assert_eq!(csv(json!([{ "id": 1, "name": "ana" }])), "id,name\n1,ana");
    assert_eq!(
        csv(json!([{ "id": 1, "name, sur": "ana" }])),
        "id,\"name, sur\"\n1,ana"
    );
    assert_eq!(
        csv(json!([{ "id": 1, "name": "ana, lima" }])),
        "id,name\n1,\"ana, lima\""
    );
    assert!(Parser::array_to_csv(&json!({ "id": 1 })).is_err());
    assert!(Parser::array_to_csv(&json!([1])).is_err());
}

/// The expected text came from `json-2-csv`. A missing key is empty, as in 5.38.0 of
/// Node.js.
#[cfg(feature = "csv")]
#[test]
fn array_to_csv_with_every_kind_of_value() {
    let rows = json!([
        { "id": 1, "name": "a\"b", "n": null, "o": { "x": 1 }, "arr": [1, 2], "b": true, "nl": "x\ny" },
        { "id": 2, "extra": "e" }
    ]);

    assert_eq!(
        Parser::array_to_csv(&rows).unwrap(),
        "id,name,n,o.x,arr,b,nl,extra\n1,\"a\"\"b\",null,1,\"[1,2]\",true,\"x\ny\",\n2,,,,,,,e"
    );
    assert_eq!(
        Parser::array_to_csv(
            &json!([{ "id": 1, "name": "a" }, { "id": 2, "name": null }, { "id": 3 }])
        )
        .unwrap(),
        "id,name\n1,a\n2,null\n3,"
    );
}

#[cfg(feature = "csv")]
#[test]
fn csv_to_array() {
    assert_eq!(
        Parser::csv_to_array("id,name\n1,ana").unwrap(),
        [json!({ "id": 1, "name": "ana" })]
    );
    assert_eq!(
        Parser::csv_to_array("id,\"name, sur\"\n1,ana").unwrap(),
        [json!({ "id": 1, "name, sur": "ana" })]
    );
    assert_eq!(
        Parser::csv_to_array("id,name\n1,\"ana, lima\"").unwrap(),
        [json!({ "id": 1, "name": "ana, lima" })]
    );
}

/// The expected values came from `json-2-csv`, except the large number, which loses
/// precision in JavaScript.
#[cfg(feature = "csv")]
#[test]
fn csv_to_array_reads_json_values() {
    let rows = Parser::csv_to_array("id,ok,none,obj,big,neg,flt,emp,sp\n1,true,null,\"{\"\"a\"\":1}\",12345678901234567890,-2,1.50,, 7 ").unwrap();

    assert_eq!(
        rows,
        [
            json!({ "id": 1, "ok": true, "none": null, "obj": { "a": 1 }, "big": 12_345_678_901_234_567_890_u64, "neg": -2, "flt": 1.5, "emp": "", "sp": 7 })
        ]
    );
    assert!(Parser::csv_to_array("a,b\n1,2,3").is_err());
}

#[cfg(feature = "csv")]
#[test]
fn csv_is_read_one_line_at_a_time() {
    let text = "id,name\n1,Ana\n2,\"Lima, Bia\"\n";
    let rows: Vec<Value> = Parser::csv_stream(text.as_bytes())
        .map(Result::unwrap)
        .collect();

    assert_eq!(
        rows,
        [
            json!({ "id": 1, "name": "Ana" }),
            json!({ "id": 2, "name": "Lima, Bia" })
        ]
    );
    assert_eq!(rows, Parser::csv_to_array(text).unwrap());

    // A line with other fields is an error, and the lines after it still come.
    let rows: Vec<_> = Parser::csv_stream("a,b\n1,2\n3\n4,5".as_bytes()).collect();

    assert_eq!(rows.len(), 3);
    assert!(rows[1].is_err() && rows[2].is_ok());

    let invalid: &[u8] = &[0xff, b',', b'\n'];
    let rows: Vec<_> = Parser::csv_stream(invalid).collect();

    assert_eq!(rows.len(), 1);
    assert!(rows[0].is_err());
}
