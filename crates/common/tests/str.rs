//! Based on `StringTest`, `UuidTest`, `UlidTest` and `OtpTest` of the Node.js version.

use std::collections::HashSet;

use athenna_common::prelude::*;

#[test]
fn random_texts_have_the_right_size_and_never_repeat() {
    for size in [0, 1, 10, 40, 1_000] {
        assert_eq!(Str::random(size).len(), size);
    }

    let tokens: HashSet<_> = (0..10_000).map(|_| Str::random(22)).collect();

    assert_eq!(tokens.len(), 10_000);
    assert!(
        tokens
            .iter()
            .all(|token| token.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    );
}

#[test]
fn finds_a_token_that_was_changed() {
    let token = Str::random_with_crc(40);
    let changed = token.replacen(
        &token[..1],
        if token.starts_with('a') { "b" } else { "a" },
        1,
    );

    assert_eq!(token.len(), 40);
    assert!(Str::has_valid_crc(&token));

    for wrong in [
        &changed,
        &token[1..],
        &token[..39],
        "",
        "1234567",
        "ação ação ação",
    ] {
        assert!(!Str::has_valid_crc(wrong), "{wrong}");
    }

    assert_eq!(Str::random_with_crc(7).len(), 7);
    assert!(Str::has_valid_crc(&Str::random_with_crc(8)));
}

#[test]
fn identifiers_are_valid_and_different() {
    assert_eq!(Str::uuid().get_version_num(), 4);
    assert_ne!(Str::uuid(), Str::uuid());
    assert_ne!(Str::ulid(), Str::ulid());
}

#[test]
fn a_ulid_starts_with_the_time() {
    let first = Str::ulid();

    std::thread::sleep(std::time::Duration::from_millis(2));

    assert!(first < Str::ulid());
    assert!(first.to_string() < Str::ulid().to_string());
}

#[test]
fn codes_only_have_digits_and_capitals() {
    let code = Str::otp();

    assert_eq!(code.len(), 6);
    assert!(
        code.bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
    );
}

#[test]
fn colors_are_always_valid() {
    for color in (0..5_000).map(|_| Str::generate_random_color()) {
        assert_eq!(color.len(), 7);
        assert!(color.starts_with('#'));
        assert!(
            color[1..]
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        );
    }
}

/// The tokens came from `crc32(token).toString(30)` of the package `crc` of Node.js.
#[test]
fn the_check_is_the_same_of_node() {
    assert!(Str::has_valid_crc("AthennaToken12fa14bl"));
    assert!(Str::has_valid_crc("a5ak5n6r"));
    assert!(!Str::has_valid_crc("AthennaToken12fa14bm"));
}

#[test]
fn a_token_without_space_for_the_check_keeps_its_size() {
    for size in [0, 1, 7, 8, 20] {
        assert_eq!(Str::random_with_crc(size).len(), size);
    }

    for token in (0..1_000).map(|_| Str::random_with_crc(20)) {
        assert!(Str::has_valid_crc(&token), "{token}");
    }
}

#[test]
fn changes_prefixes() {
    let id = Str::uuid();
    let user = Str::inject_prefix("tkn", id);

    assert_eq!(user, format!("tkn::{id}"));
    assert_eq!(Str::get_prefix(&user), Some("tkn"));
    assert_eq!(Str::get_prefix(&id.to_string()), None);
    assert_eq!(Str::remove_prefix(&user), id.to_string());
    assert_eq!(Str::change_prefix("any", &user), format!("any::{id}"));
}

#[test]
fn changes_the_case() {
    let text = "Hello world";

    assert_eq!(Str::to_camel_case(text), "helloWorld");
    assert_eq!(Str::to_pascal_case(text), "HelloWorld");
    assert_eq!(Str::to_snake_case(text), "hello_world");
    assert_eq!(Str::to_constant_case(text), "HELLO_WORLD");
    assert_eq!(Str::to_dot_case(text), "hello.world");
    assert_eq!(Str::to_sentence_case(text), "Hello world");
    assert_eq!(Str::to_capital_case(text), "Hello World");
    assert_eq!(Str::to_no_case(text), "hello world");
    assert_eq!(Str::to_dash_case(text), "hello-world");
    assert_eq!(Str::to_header_case(text), "Hello-World");
}

/// The expected values came from the `change-case` library, which Node.js uses.
#[test]
fn finds_the_words_as_the_node_version() {
    let texts = [
        ("HTTPServer id", "http_server_id"),
        ("user 2 name", "user_2_name"),
        ("athennaFramework_2", "athenna_framework_2"),
        ("createdAt", "created_at"),
        ("", ""),
        ("--", ""),
    ];

    for (text, expected) in texts {
        assert_eq!(Str::to_snake_case(text), expected);
    }
}

/// As in Node.js, a word that starts with a number keeps a `_` before it in
/// `camelCase`, so the text comes back the same.
#[test]
fn numbers_come_back_the_same() {
    let texts = [
        ("line_1", "line_1", "Line_1"),
        ("line1", "line1", "Line1"),
        ("address_line_1", "addressLine_1", "AddressLine_1"),
        ("item_10_name", "item_10Name", "Item_10Name"),
        ("user 2 name", "user_2Name", "User_2Name"),
        ("v1.2.3", "v1_2_3", "V1_2_3"),
        ("2ndItem", "2ndItem", "2ndItem"),
    ];

    for (text, camel, pascal) in texts {
        assert_eq!(Str::to_camel_case(text), camel, "{text}");
        assert_eq!(Str::to_pascal_case(text), pascal, "{text}");
    }

    for snake in [
        "line_1",
        "address_line_1",
        "address2",
        "item_10_name",
        "sha256_hash",
    ] {
        assert_eq!(Str::to_snake_case(&Str::to_camel_case(snake)), snake);
    }
}

#[test]
fn keeps_letters_with_accents() {
    assert_eq!(Str::to_dash_case("Olá Mundo"), "olá-mundo");
    assert_eq!(Str::to_sentence_case("ação"), "Ação");
}

#[test]
fn never_shows_more_than_half_of_a_token() {
    let token = "1234567890";

    assert_eq!(Str::to_redacted_token(token, 5), "12345...+5");
    assert_eq!(Str::to_redacted_token(token, 3), "123...+7");
    assert_eq!(Str::to_redacted_token(token, 10), "12345...+5");
    assert_eq!(Str::to_redacted_token("ação", 10), "aç...+2");
    assert_eq!(Str::to_redacted_token("", 10), "...+0");
}

#[test]
fn normalizes_base64() {
    assert_eq!(Str::normalize_base64("+++///==="), "---___");
}

/// The expected values came from the `pluralize` library, which Node.js uses.
#[test]
fn finds_the_plural_and_the_singular() {
    let words = [
        ("person", "people"),
        ("company", "companies"),
        ("status", "statuses"),
        ("bus", "buses"),
        ("user_id", "user_ids"),
        ("child", "children"),
        ("media", "media"),
        ("address", "addresses"),
        ("Hello world", "Hello worlds"),
    ];

    for (singular, plural) in words {
        assert_eq!(Str::pluralize(singular), plural);
        assert_eq!(Str::singularize(plural), singular);
    }
}

#[test]
fn writes_positions() {
    let numbers = [
        (0, "0th"),
        (1, "1st"),
        (2, "2nd"),
        (3, "3rd"),
        (10, "10th"),
        (11, "11th"),
        (13, "13th"),
        (21, "21st"),
        (100, "100th"),
        (111, "111th"),
        (1000, "1000th"),
        (-1, "-1st"),
    ];

    for (number, expected) in numbers {
        assert_eq!(Str::ordinalize(number), expected);
    }
}
