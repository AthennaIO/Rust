//! The command `key:generate`. It runs in a folder of its own, so this file has one test:
//! the folder of the program is the same for all the tests of a file.
#![cfg(feature = "testing")]
#![allow(clippy::unwrap_used)]

use athenna_artisan::__private::run;
use athenna_artisan::CommandLogger;
use athenna_artisan::prelude::*;
use athenna_config::Env;
use athenna_crypt::Crypt;

/// The line of the key in `.env`.
fn key_line() -> String {
    std::fs::read_to_string(".env")
        .unwrap()
        .lines()
        .find(|line| line.starts_with("APP_KEY="))
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn generates_the_key_of_the_application() {
    let folder = std::env::temp_dir().join(format!("athenna-key-generate-{}", std::process::id()));

    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(".env.example"), "APP_NAME=Athenna\nAPP_KEY=\n").unwrap();
    std::env::set_current_dir(&folder).unwrap();

    // Without `.env`: a copy of `.env.example`, with a key that works.
    let logger = CommandLogger::fake();

    Artisan::call("key:generate").await.unwrap();

    let first = key_line();

    assert!(
        std::fs::read_to_string(".env")
            .unwrap()
            .starts_with("APP_NAME=Athenna\n")
    );
    assert_eq!(first.len(), "APP_KEY=base64:".len() + 44);
    logger
        .stdout()
        .assert_logged("Application key set successfully.");
    logger.assert_not_logged(&first["APP_KEY=".len()..]);

    let secret = Crypt::encrypt_string("the token of an API").unwrap();

    Env::clear();
    assert!(Env::load_file(".env").unwrap());
    assert_eq!(
        Crypt::decrypt_string(&secret).unwrap(),
        "the token of an API"
    );

    // A key that is set stays, unless `--force`.
    let error = Artisan::call("key:generate").await.unwrap_err();

    assert_eq!(error.code, "E_KEY_ALREADY_SET");
    assert!(!error.to_string().contains("base64:"));
    assert_eq!(key_line(), first);

    Artisan::call("key:generate --force").await.unwrap();

    assert_ne!(key_line(), first);

    // `--show` writes a new key to the terminal, as `tests/child.rs` checks, and changes no
    // file.
    let logger = CommandLogger::fake();
    let second = key_line();

    Artisan::call("key:generate --show").await.unwrap();

    assert_eq!(key_line(), second);
    assert_eq!(logger.output(), "");

    // With an environment, the file of the environment, when it exists.
    std::fs::write(".env.staging", "APP_NAME=Staging\nAPP_KEY=\n").unwrap();

    let arguments = ["app", "key:generate", "--env", "staging"]
        .map(String::from)
        .to_vec();
    let code = run(
        arguments,
        None,
        None,
        Box::new(std::io::sink()),
        Box::new(std::io::sink()),
    )
    .await;
    let staging = std::fs::read_to_string(".env.staging").unwrap();

    assert_eq!(code, 0);
    assert!(staging.starts_with("APP_NAME=Staging\nAPP_KEY=base64:"));
    assert_eq!(key_line(), second);

    // Otherwise `.env`, as Laravel does.
    Env::set("APP_ENV", "production");
    Artisan::call("key:generate --force").await.unwrap();
    Env::set("APP_ENV", "");

    assert_ne!(key_line(), second);
    assert!(!std::path::Path::new(".env.production").exists());

    // The `APP_ENV` written in `.env` counts only when its file exists, as for `Env::load()`.
    std::fs::write(".env", "APP_ENV=local\nAPP_KEY=\n").unwrap();
    Env::clear();

    let loaded = Env::load().unwrap();

    assert_eq!(Some(Env::file()), loaded);
    Artisan::call("key:generate").await.unwrap();
    assert!(key_line().starts_with("APP_KEY=base64:"));
    assert!(!std::path::Path::new(".env.local").exists());

    // A new `APP_ENV` after the load has another file.
    Env::set("APP_ENV", "staging");
    assert!(Env::file().ends_with(".env.staging"));

    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}
