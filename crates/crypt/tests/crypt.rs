//! Encryption, purposes, keys and signatures.

use std::time::Duration;

use athenna_common::{Exception, Time};
use athenna_config::prelude::*;
use athenna_crypt::prelude::*;

const KEY: &str = "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=";
const OTHER_KEY: &str = "base64:QW5vdGhlcktleUZvclRoZVRlc3RzV2l0aDMyQnl0ZXM=";
const TEXT_KEY: &str = "example-application-key-with-32-chars!";

fn use_key(key: &str) {
    Env::set("APP_KEY", key);
    Config::clear();
}

#[test]
fn encrypts_and_decrypts_a_text() {
    use_key(KEY);

    let token = Crypt::encrypt_string("the token of an API").unwrap();

    assert_ne!(token, "the token of an API");
    assert_eq!(
        Crypt::decrypt_string(&token).unwrap(),
        "the token of an API"
    );
}

#[test]
fn the_same_text_is_encrypted_differently_each_time() {
    use_key(KEY);

    assert_ne!(
        Crypt::encrypt_string("secret").unwrap(),
        Crypt::encrypt_string("secret").unwrap()
    );
}

#[test]
fn the_encrypted_text_can_be_part_of_a_url() {
    use_key(KEY);

    let token = Crypt::encrypt_string("a text with some size, to fill more characters").unwrap();

    assert!(
        token
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
    );
}

#[test]
fn encrypts_any_value_as_json() {
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Login {
        user: u32,
        name: String,
    }

    use_key(KEY);

    let login = Login {
        user: 10,
        name: "Ana Lima".to_string(),
    };
    let token = Crypt::encrypt(&login).unwrap();

    assert_eq!(Crypt::decrypt::<Login>(&token).unwrap(), login);
}

#[test]
fn a_value_of_another_type_is_a_server_error() {
    use_key(KEY);

    let token = Crypt::encrypt(&"a decrypted secret").unwrap();
    let error = Crypt::decrypt::<u32>(&token).unwrap_err();

    assert!(matches!(error, CryptError::Json { .. }));

    let exception = Exception::from(error);
    let written = format!(
        "{} {:?} {} {:?}",
        exception.message,
        exception,
        exception.to_json(),
        exception.causes()
    );

    assert_eq!(exception.status, 500);
    assert!(!written.contains("decrypted secret"), "{written}");
}

#[test]
fn a_changed_value_is_refused() {
    use_key(KEY);

    let token = Crypt::encrypt_string("secret").unwrap();
    let middle = token.len() / 2;
    let changed = if &token[middle..=middle] == "A" {
        "B"
    } else {
        "A"
    };
    let changed = format!("{}{changed}{}", &token[..middle], &token[middle + 1..]);

    for wrong in [
        changed.as_str(),
        &token[..token.len() - 2],
        "",
        "not base64 !",
        "AQ",
    ] {
        assert!(
            matches!(Crypt::decrypt_string(wrong), Err(CryptError::Invalid)),
            "{wrong}"
        );
    }
}

#[test]
fn a_value_that_was_not_encrypted_is_a_client_error() {
    use_key(KEY);

    let error = Crypt::decrypt_string("not encrypted").unwrap_err();

    assert_eq!(Exception::from(error).status, 400);
}

#[test]
fn a_value_of_another_key_is_refused() {
    use_key(KEY);

    let token = Crypt::encrypt_string("secret").unwrap();

    use_key(OTHER_KEY);

    assert!(matches!(
        Crypt::decrypt_string(&token),
        Err(CryptError::Invalid)
    ));
}

#[test]
fn a_previous_key_still_decrypts_what_it_encrypted() {
    use_key(KEY);

    let old = Crypt::encrypt_string("old secret").unwrap();

    Env::set("APP_PREVIOUS_KEYS", KEY);
    use_key(OTHER_KEY);

    assert_eq!(Crypt::decrypt_string(&old).unwrap(), "old secret");

    // A new value uses the current key, so it no longer needs the old one.
    let new = Crypt::encrypt_string("new secret").unwrap();

    Env::set("APP_PREVIOUS_KEYS", "");
    Config::clear();

    assert_eq!(Crypt::decrypt_string(&new).unwrap(), "new secret");
    assert!(Crypt::decrypt_string(&old).is_err());
}

#[test]
fn a_purpose_only_decrypts_its_own_values() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .encrypt_string("ana@example.com")
        .unwrap();

    assert_eq!(
        Crypt::purpose("signup").decrypt_string(&ticket).unwrap(),
        "ana@example.com"
    );
    assert!(matches!(
        Crypt::purpose("invite").decrypt_string(&ticket),
        Err(CryptError::Invalid)
    ));
    assert!(matches!(
        Crypt::decrypt_string(&ticket),
        Err(CryptError::Invalid)
    ));

    let token = Crypt::encrypt_string("ana@example.com").unwrap();

    assert!(Crypt::purpose("signup").decrypt_string(&token).is_err());
}

#[test]
fn a_purpose_encrypts_any_value_as_json() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup").encrypt(&("ana", 7)).unwrap();

    assert_eq!(
        Crypt::purpose("signup")
            .decrypt::<(String, u32)>(&ticket)
            .unwrap(),
        ("ana".to_string(), 7)
    );
}

#[test]
fn a_value_is_decrypted_before_it_expires() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(30.minutes())
        .encrypt_string("ana")
        .unwrap();

    assert_eq!(
        Crypt::purpose("signup").decrypt_string(&ticket).unwrap(),
        "ana"
    );
}

#[test]
fn an_expired_value_is_refused() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(Duration::from_millis(1))
        .encrypt_string("ana")
        .unwrap();

    std::thread::sleep(Duration::from_millis(5));

    let error = Crypt::purpose("signup")
        .decrypt_string(&ticket)
        .unwrap_err();

    assert!(matches!(error, CryptError::Expired));
    assert_eq!(Exception::from(error).status, 400);
}

#[test]
fn an_expired_value_of_another_purpose_is_invalid_not_expired() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(Duration::from_millis(1))
        .encrypt_string("ana")
        .unwrap();

    std::thread::sleep(Duration::from_millis(5));

    assert!(matches!(
        Crypt::purpose("invite").decrypt_string(&ticket),
        Err(CryptError::Invalid)
    ));
}

#[test]
fn a_key_of_text_works_as_in_node() {
    use_key(TEXT_KEY);

    let token = Crypt::encrypt_string("secret").unwrap();

    assert_eq!(Crypt::decrypt_string(&token).unwrap(), "secret");
}

#[test]
fn an_empty_key_cannot_encrypt() {
    use_key("");

    assert!(matches!(
        Crypt::encrypt_string("secret"),
        Err(CryptError::MissingKey)
    ));
    assert!(matches!(Crypt::hmac("secret"), Err(CryptError::MissingKey)));
}

#[test]
fn a_short_key_cannot_encrypt() {
    use_key("short-key");

    let error = Crypt::encrypt_string("secret").unwrap_err();

    assert!(matches!(
        error,
        CryptError::InvalidKey {
            name: "APP_KEY",
            ..
        }
    ));
    assert_eq!(
        error.to_string(),
        "`APP_KEY` cannot be used: it has less than 32 bytes"
    );
}

#[test]
fn a_key_with_wrong_base64_cannot_encrypt() {
    use_key("base64:not!base64!at!all!but!long!enough!to!pass!");

    assert!(matches!(
        Crypt::encrypt_string("secret"),
        Err(CryptError::InvalidKey {
            name: "APP_KEY",
            ..
        })
    ));
}

#[test]
fn a_short_previous_key_cannot_decrypt() {
    Env::set("APP_PREVIOUS_KEYS", "short-key");
    use_key(KEY);

    let error = Crypt::decrypt_string("anything").unwrap_err();

    assert!(matches!(
        error,
        CryptError::InvalidKey {
            name: "APP_PREVIOUS_KEYS",
            ..
        }
    ));
}

#[test]
fn the_errors_never_show_the_key() {
    for key in [
        "short-key",
        "base64:not!base64!at!all!but!long!enough!to!pass!",
    ] {
        use_key(key);

        let error = Exception::from(Crypt::encrypt_string("secret").unwrap_err());
        let written = format!("{error:?} {} {}", error.to_json(), error.message);

        assert!(!written.contains(key), "{written}");
        assert!(!written.contains("not!base64"), "{written}");
    }
}

#[test]
fn a_generated_key_encrypts() {
    let key = Crypt::generate_key().unwrap();

    use_key(key.expose());

    let token = Crypt::encrypt_string("secret").unwrap();

    assert_eq!(Crypt::decrypt_string(&token).unwrap(), "secret");
    assert_eq!(key.expose().len(), "base64:".len() + 44);
    assert_eq!(format!("{key:?}"), "***");
}

#[test]
fn the_hmac_is_the_same_as_string_hash_of_node() {
    // Created by `String.hash()` of `@athenna/common` 5.37.0, with the same keys.
    use_key(TEXT_KEY);

    assert_eq!(
        Crypt::hmac("123456").unwrap(),
        "156533b981ab84de6224a58f0615cf9cd7a756e1a9bfba96cf50d29c4fc7804e"
    );
    assert_eq!(
        Crypt::hmac("João Ação").unwrap(),
        "583ca00e00b246ca2a1c8d415c859880543c14c4c4151940780797bcc4aeae4d"
    );
    assert_eq!(
        format!("token_{}", Crypt::hmac("token-value").unwrap()),
        "token_ae3e9f07fd98ba64891f123864d23df31a8634cd9d99a1e559de5b81deb7543e"
    );
    assert_eq!(
        Crypt::hmac("").unwrap(),
        "50da8c6da05a7a495944c746e10f962220210dfe5876037374e3c6091d0d54aa"
    );
}

#[test]
fn the_hmac_uses_the_whole_text_of_a_base64_key_as_node() {
    use_key(KEY);

    assert_eq!(
        Crypt::hmac("123456").unwrap(),
        "086f0e6f540df5d2fd56a792043c85d942959200163a1a037b9afa9076da1596"
    );
}

#[test]
fn signs_with_another_key_as_string_hash_of_node() {
    assert_eq!(
        Crypt::hmac_with("secret1", "ana"),
        "091b0929e045a59a196c356551572a992a4f6c507b0556de45b806539a6c97bc"
    );
    assert_eq!(
        Crypt::hmac_with("secret2", "ana"),
        "92574d337583addcb1a8ed4e9dc131c564fa65f72a31f3642d7ae1ea966d5edb"
    );
    assert_eq!(
        format!("token_{}", Crypt::hmac_with("secret1", "ana")),
        "token_091b0929e045a59a196c356551572a992a4f6c507b0556de45b806539a6c97bc"
    );
}

#[test]
fn verifies_a_signature() {
    use_key(TEXT_KEY);

    let saved = Crypt::hmac("123456").unwrap();

    assert!(Crypt::verify_hmac(&saved, "123456").unwrap());
    assert!(!Crypt::verify_hmac(&saved, "123457").unwrap());
    assert!(!Crypt::verify_hmac(&saved[..10], "123456").unwrap());
    assert!(!Crypt::verify_hmac("", "123456").unwrap());

    let with_key = Crypt::hmac_with("secret1", "ana");

    assert!(Crypt::equals(&with_key, Crypt::hmac_with("secret1", "ana")));
}

#[test]
fn compares_in_constant_time() {
    assert!(Crypt::equals("", ""));
    assert!(Crypt::equals(b"abc", "abc"));
    assert!(!Crypt::equals("abc", "abd"));
    assert!(!Crypt::equals("abc", "ab"));
}

#[test]
fn hashes_with_sha256() {
    assert_eq!(
        Crypt::sha256(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        Crypt::sha256("ana@example.com"),
        "8e43ca37701228e74983efdbd0cff5c16b3b1e5d4e29a7c05626d4d25a018e11"
    );
}

#[test]
fn a_key_set_in_a_test_is_seen_at_once() {
    use_key(KEY);

    let token = Crypt::encrypt_string("secret").unwrap();

    Config::set("app.key", OTHER_KEY).unwrap();

    assert!(Crypt::decrypt_string(&token).is_err());
}

#[test]
fn a_secret_field_keeps_its_real_value() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Integration {
        name: String,
        api_key: athenna_common::Secret<String>,
    }

    use_key(KEY);

    let integration = Integration {
        name: "billing".to_string(),
        api_key: athenna_common::Secret::new("the real key".to_string()),
    };
    let token = Crypt::encrypt(&integration).unwrap();
    let decrypted: Integration = Crypt::decrypt(&token).unwrap();

    assert_eq!(decrypted.api_key.expose(), "the real key");
    assert_eq!(format!("{:?}", decrypted.api_key), "***");
}

#[test]
fn a_text_is_never_decrypted_as_a_struct() {
    #[derive(Debug, serde::Deserialize)]
    #[allow(dead_code)]
    struct Login {
        user: u32,
        admin: bool,
    }

    use_key(KEY);

    // A text that someone chose, encrypted by the application, as a token of an API.
    let chosen = Crypt::encrypt_string(r#"{"user":1,"admin":true}"#).unwrap();

    assert!(matches!(
        Crypt::decrypt::<Login>(&chosen),
        Err(CryptError::Invalid)
    ));

    let json = Crypt::encrypt(&"a text").unwrap();

    assert!(matches!(
        Crypt::decrypt_string(&json),
        Err(CryptError::Invalid)
    ));

    let chosen = Crypt::purpose("signup")
        .encrypt_string(r#"{"user":1,"admin":true}"#)
        .unwrap();

    assert!(matches!(
        Crypt::purpose("signup").decrypt::<Login>(&chosen),
        Err(CryptError::Invalid)
    ));
}

#[test]
fn a_time_of_zero_expires_at_once() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(Duration::ZERO)
        .encrypt_string("ana")
        .unwrap();

    assert!(matches!(
        Crypt::purpose("signup").decrypt_string(&ticket),
        Err(CryptError::Expired)
    ));
}

#[test]
fn a_time_shorter_than_a_millisecond_is_not_lost() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(Duration::from_micros(900))
        .encrypt_string("ana")
        .unwrap();

    std::thread::sleep(Duration::from_millis(3));

    assert!(matches!(
        Crypt::purpose("signup").decrypt_string(&ticket),
        Err(CryptError::Expired)
    ));
}

#[test]
fn a_very_long_time_never_overflows() {
    use_key(KEY);

    let ticket = Crypt::purpose("signup")
        .expires_in(Duration::MAX)
        .encrypt_string("ana")
        .unwrap();

    assert_eq!(
        Crypt::purpose("signup").decrypt_string(&ticket).unwrap(),
        "ana"
    );
}

#[test]
fn spaces_around_a_value_are_refused() {
    use_key(KEY);

    let token = Crypt::encrypt_string("secret").unwrap();

    for wrong in [
        format!(" {token}"),
        format!("{token}\n"),
        format!("\t{token} "),
    ] {
        assert!(matches!(
            Crypt::decrypt_string(&wrong),
            Err(CryptError::Invalid)
        ));
    }
}

#[test]
fn a_previous_key_with_a_comma_is_written_as_a_json_list() {
    let old = "an-old-key-of-text,with-a-comma-in-the-middle";

    use_key(old);

    let token = Crypt::encrypt_string("secret").unwrap();

    Env::set("APP_PREVIOUS_KEYS", serde_json::json!([old]).to_string());
    use_key(OTHER_KEY);

    assert_eq!(Crypt::decrypt_string(&token).unwrap(), "secret");
}

#[test]
fn the_crates_of_athenna_encrypt_with_keys_of_their_own() {
    use athenna_crypt::framework;

    use_key(KEY);

    let value = framework::seal("athenna:http:v1:cookie", b"theme", None, b"dark").unwrap();

    assert_eq!(
        framework::open("athenna:http:v1:cookie", b"theme", &value).unwrap(),
        b"dark"
    );
    // Another context, another use, or a use of `Crypt`, never opens it.
    assert!(matches!(
        framework::open("athenna:http:v1:cookie", b"tour", &value),
        Err(CryptError::Invalid)
    ));
    assert!(framework::open("athenna:http:v1:session", b"theme", &value).is_err());
    assert!(Crypt::decrypt_string(&value).is_err());
    assert!(matches!(
        framework::seal("athenna:crypt:v1:text", b"", None, b"dark"),
        Err(CryptError::Invalid)
    ));

    // A previous key still opens it.
    Env::set("APP_PREVIOUS_KEYS", KEY);
    use_key(OTHER_KEY);

    assert_eq!(
        framework::open("athenna:http:v1:cookie", b"theme", &value).unwrap(),
        b"dark"
    );

    Env::set("APP_PREVIOUS_KEYS", "");
    Config::clear();
}

#[test]
fn the_crates_of_athenna_sign_with_keys_of_their_own() {
    use athenna_crypt::framework;

    const INFO: &str = "athenna:http:v1:signed-url";

    use_key(KEY);

    let signature = framework::sign(INFO, b"/unsubscribe/7").unwrap();

    assert!(framework::verify(INFO, b"/unsubscribe/7", &signature).unwrap());
    // Other bytes, another use, or `Crypt::hmac()`, never match.
    assert!(!framework::verify(INFO, b"/unsubscribe/8", &signature).unwrap());
    assert!(
        !framework::verify(
            "athenna:storage:v1:signed-url",
            b"/unsubscribe/7",
            &signature
        )
        .unwrap()
    );
    assert_ne!(signature, Crypt::hmac("/unsubscribe/7").unwrap());
    assert!(matches!(
        framework::sign("athenna:crypt:v1:hmac", b"/unsubscribe/7"),
        Err(CryptError::Invalid)
    ));

    // A previous key still verifies it, and never signs.
    Env::set("APP_PREVIOUS_KEYS", KEY);
    use_key(OTHER_KEY);

    assert!(framework::verify(INFO, b"/unsubscribe/7", &signature).unwrap());
    assert_ne!(framework::sign(INFO, b"/unsubscribe/7").unwrap(), signature);

    Env::set("APP_PREVIOUS_KEYS", "");
    use_key(OTHER_KEY);

    assert!(!framework::verify(INFO, b"/unsubscribe/7", &signature).unwrap());
    Config::clear();
}
