use std::time::Duration;

use athenna_common::__private::with_exposed_secrets;
use athenna_common::Secret;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::seal::Kind;
use crate::{CryptError, key, seal};

/// Encrypt and sign values with the key of the application, `APP_KEY`.
///
/// It encrypts with AES-256-GCM, so a value that was changed is refused instead of
/// decrypted to something else. Each value has a random nonce, so encrypting the same text
/// twice gives two different results. The keys of `APP_PREVIOUS_KEYS` still decrypt what
/// they encrypted.
///
/// # Examples
///
/// ```
/// use athenna_crypt::prelude::*;
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
///
/// let token = Crypt::encrypt_string("the token of an API")?;
///
/// assert_eq!(Crypt::decrypt_string(&token)?, "the token of an API");
/// # Ok::<(), CryptError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Crypt;

/// Values encrypted for one purpose, which no other purpose decrypts, and that may expire.
///
/// Create it with [`Crypt::purpose()`].
///
/// # Examples
///
/// ```
/// use athenna_crypt::prelude::*;
/// use athenna_common::Time;
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
///
/// let ticket = Crypt::purpose("signup").expires_in(30.minutes()).encrypt_string("ana@example.com")?;
///
/// assert_eq!(Crypt::purpose("signup").decrypt_string(&ticket)?, "ana@example.com");
/// assert!(Crypt::purpose("invite").decrypt_string(&ticket).is_err());
/// # Ok::<(), CryptError>(())
/// ```
#[derive(Debug, Clone)]
pub struct Purpose {
    name: String,
    expires_in: Option<Duration>,
}

impl Crypt {
    /// Encrypt a text, such as the token of an API that you save in the database.
    ///
    /// # Errors
    ///
    /// [`CryptError::MissingKey`] or [`CryptError::InvalidKey`] when `APP_KEY` cannot be used.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let first = Crypt::encrypt_string("secret")?;
    /// let second = Crypt::encrypt_string("secret")?;
    ///
    /// assert_ne!(first, second);
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn encrypt_string(text: &str) -> Result<String, CryptError> {
        seal::seal(&seal::info(Kind::Text, None), &[], None, text.as_bytes())
    }

    /// Decrypt a text that [`Crypt::encrypt_string()`] encrypted.
    ///
    /// # Errors
    ///
    /// [`CryptError::Invalid`] when the text was changed, or encrypted by a key that is not
    /// `APP_KEY` nor one of `APP_PREVIOUS_KEYS`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let token = Crypt::encrypt_string("secret")?;
    ///
    /// assert_eq!(Crypt::decrypt_string(&token)?, "secret");
    /// assert!(matches!(Crypt::decrypt_string("changed"), Err(CryptError::Invalid)));
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn decrypt_string(text: &str) -> Result<String, CryptError> {
        text_of(seal::open(&seal::info(Kind::Text, None), &[], text)?)
    }

    /// Encrypt any value that serde writes, as JSON.
    ///
    /// # Errors
    ///
    /// [`CryptError::Json`] when the value cannot be JSON, and the errors of
    /// [`Crypt::encrypt_string()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
    /// struct Login {
    ///     user: u32,
    /// }
    ///
    /// let token = Crypt::encrypt(&Login { user: 10 })?;
    /// let login: Login = Crypt::decrypt(&token)?;
    ///
    /// assert_eq!(login, Login { user: 10 });
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn encrypt(value: &impl Serialize) -> Result<String, CryptError> {
        seal::seal(&seal::info(Kind::Json, None), &[], None, &to_json(value)?)
    }

    /// Decrypt a value that [`Crypt::encrypt()`] encrypted, to the type you ask for.
    ///
    /// # Errors
    ///
    /// [`CryptError::Json`] when the value is of another type, and the errors of
    /// [`Crypt::decrypt_string()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let token = Crypt::encrypt(&vec![1, 2, 3])?;
    /// let numbers: Vec<u8> = Crypt::decrypt(&token)?;
    ///
    /// assert_eq!(numbers, [1, 2, 3]);
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn decrypt<T: DeserializeOwned>(text: &str) -> Result<T, CryptError> {
        from_json(&seal::open(&seal::info(Kind::Json, None), &[], text)?)
    }

    /// Encrypt for one purpose, such as `"signup"`. Only the same purpose decrypts it, so a
    /// ticket of a sign up is never accepted as the link of an invite.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let link = Crypt::purpose("invite").encrypt_string("team 7")?;
    ///
    /// assert_eq!(Crypt::purpose("invite").decrypt_string(&link)?, "team 7");
    /// assert!(Crypt::decrypt_string(&link).is_err());
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn purpose(name: &str) -> Purpose {
        Purpose {
            name: name.to_string(),
            expires_in: None,
        }
    }

    /// Sign a text with `APP_KEY`, with HMAC-SHA256 in hexadecimal. The key of the HMAC is
    /// the text of `APP_KEY` as it is written, so a key with `base64:` is not decoded first.
    ///
    /// Use it to find a value without saving it, such as a code that was sent by email: save
    /// the signature, and compare with [`Crypt::verify_hmac()`]. It is the only use of
    /// `APP_KEY` as it is, without a key of its own.
    ///
    /// # Errors
    ///
    /// [`CryptError::MissingKey`] or [`CryptError::InvalidKey`] when `APP_KEY` cannot be used.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "example-application-key-with-32-chars!");
    /// assert_eq!(
    ///     Crypt::hmac("123456")?,
    ///     "156533b981ab84de6224a58f0615cf9cd7a756e1a9bfba96cf50d29c4fc7804e"
    /// );
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn hmac(value: impl AsRef<[u8]>) -> Result<String, CryptError> {
        let key = key::text()?;

        Ok(Self::hmac_with(key.expose(), value))
    }

    /// Check if a signature of [`Crypt::hmac()`] is of this value, in constant time.
    ///
    /// # Errors
    ///
    /// [`CryptError::MissingKey`] or [`CryptError::InvalidKey`] when `APP_KEY` cannot be used.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let saved = Crypt::hmac("123456")?;
    ///
    /// assert!(Crypt::verify_hmac(&saved, "123456")?);
    /// assert!(!Crypt::verify_hmac(&saved, "654321")?);
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn verify_hmac(signature: &str, value: impl AsRef<[u8]>) -> Result<bool, CryptError> {
        Ok(Self::equals(signature, Self::hmac(value)?))
    }

    /// Sign a text with another key, with HMAC-SHA256 in hexadecimal, such as to check the
    /// webhook of another service.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// let signature = Crypt::hmac_with("the secret of the webhook", r#"{"id":1}"#);
    ///
    /// assert_eq!(signature.len(), 64);
    /// assert!(Crypt::equals(&signature, Crypt::hmac_with("the secret of the webhook", r#"{"id":1}"#)));
    /// ```
    pub fn hmac_with(key: impl AsRef<[u8]>, value: impl AsRef<[u8]>) -> String {
        // HMAC accepts a key of any size, so this never fails.
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key.as_ref())
            .unwrap_or_else(|_| <Hmac<Sha256> as KeyInit>::new(&Default::default()));

        mac.update(value.as_ref());

        hex(&mac.finalize().into_bytes())
    }

    /// The SHA-256 of a text, in hexadecimal, such as to compare files or to send an email
    /// that a service asks hashed. It has no key: never use it for passwords.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// assert_eq!(
    ///     Crypt::sha256("ana@example.com"),
    ///     "8e43ca37701228e74983efdbd0cff5c16b3b1e5d4e29a7c05626d4d25a018e11"
    /// );
    /// ```
    pub fn sha256(value: impl AsRef<[u8]>) -> String {
        hex(&Sha256::digest(value.as_ref()))
    }

    /// Compare two texts in constant time, so the time of the answer does not show how much
    /// of a guess is right. Use it for signatures and tokens. Texts of different sizes are
    /// different at once, which only shows the size.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// assert!(Crypt::equals("a1b2", "a1b2"));
    /// assert!(!Crypt::equals("a1b2", "a1b3"));
    /// assert!(!Crypt::equals("a1b2", "a1"));
    /// ```
    pub fn equals(first: impl AsRef<[u8]>, second: impl AsRef<[u8]>) -> bool {
        first.as_ref().ct_eq(second.as_ref()).into()
    }

    /// Create a new key for `APP_KEY`: 32 random bytes of the operating system, in base64,
    /// as Laravel writes it.
    ///
    /// # Errors
    ///
    /// [`CryptError::Random`] when the operating system cannot create random values.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// let key = Crypt::generate_key()?;
    ///
    /// assert!(key.expose().starts_with("base64:"));
    /// assert_ne!(key.expose(), Crypt::generate_key()?.expose());
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn generate_key() -> Result<Secret<String>, CryptError> {
        let mut bytes = [0; 32];

        key::random(&mut bytes)?;

        Ok(Secret::new(format!("base64:{}", STANDARD.encode(bytes))))
    }
}

impl Purpose {
    /// Make what it encrypts expire after a time. Decrypting after it gives
    /// [`CryptError::Expired`].
    ///
    /// The time goes inside the encrypted value, so it only changes what this purpose
    /// encrypts: when decrypting, the time of the value counts, and this one is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # use athenna_common::Time;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let link = Crypt::purpose("reset").expires_in(1.milliseconds()).encrypt_string("ana")?;
    ///
    /// std::thread::sleep(5.milliseconds());
    ///
    /// assert!(matches!(Crypt::purpose("reset").decrypt_string(&link), Err(CryptError::Expired)));
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn expires_in(mut self, time: Duration) -> Self {
        self.expires_in = Some(time);
        self
    }

    /// Encrypt a text for this purpose.
    ///
    /// # Errors
    ///
    /// The ones of [`Crypt::encrypt_string()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let link = Crypt::purpose("invite").encrypt_string("team 7")?;
    ///
    /// assert_eq!(Crypt::purpose("invite").decrypt_string(&link)?, "team 7");
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn encrypt_string(&self, text: &str) -> Result<String, CryptError> {
        seal::seal(
            &self.info(Kind::Text),
            &[],
            self.expires_in,
            text.as_bytes(),
        )
    }

    /// Decrypt a text of this purpose.
    ///
    /// # Errors
    ///
    /// [`CryptError::Expired`] when its time is over, and the ones of
    /// [`Crypt::decrypt_string()`], also when it is of another purpose.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let link = Crypt::purpose("invite").encrypt_string("team 7")?;
    ///
    /// assert!(matches!(Crypt::purpose("signup").decrypt_string(&link), Err(CryptError::Invalid)));
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn decrypt_string(&self, text: &str) -> Result<String, CryptError> {
        text_of(seal::open(&self.info(Kind::Text), &[], text)?)
    }

    /// Encrypt any value that serde writes, for this purpose.
    ///
    /// # Errors
    ///
    /// The ones of [`Crypt::encrypt()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # use athenna_common::Time;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let ticket = Crypt::purpose("signup").expires_in(30.minutes()).encrypt(&("ana", 7))?;
    /// let (name, team): (String, u32) = Crypt::purpose("signup").decrypt(&ticket)?;
    ///
    /// assert_eq!((name.as_str(), team), ("ana", 7));
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn encrypt(&self, value: &impl Serialize) -> Result<String, CryptError> {
        seal::seal(
            &self.info(Kind::Json),
            &[],
            self.expires_in,
            &to_json(value)?,
        )
    }

    /// Decrypt a value of this purpose, to the type you ask for.
    ///
    /// # Errors
    ///
    /// The ones of [`Purpose::decrypt_string()`] and of [`Crypt::decrypt()`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
    /// let ticket = Crypt::purpose("signup").encrypt(&10)?;
    /// let user: u32 = Crypt::purpose("signup").decrypt(&ticket)?;
    ///
    /// assert_eq!(user, 10);
    /// # Ok::<(), CryptError>(())
    /// ```
    pub fn decrypt<T: DeserializeOwned>(&self, text: &str) -> Result<T, CryptError> {
        from_json(&seal::open(&self.info(Kind::Json), &[], text)?)
    }
}

impl Purpose {
    fn info(&self, kind: Kind) -> String {
        seal::info(kind, Some(&self.name))
    }
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, CryptError> {
    // A `Secret` writes its real value here, or it would be encrypted as `***` and lost. The
    // JSON never leaves this function without being encrypted.
    with_exposed_secrets(|| serde_json::to_vec(value)).map_err(|_| CryptError::Json {
        reason: "the value could not be written as JSON",
    })
}

fn from_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, CryptError> {
    serde_json::from_slice(bytes).map_err(|_| CryptError::Json {
        reason: "the decrypted value is not of the type you asked for",
    })
}

fn text_of(bytes: Vec<u8>) -> Result<String, CryptError> {
    String::from_utf8(bytes).map_err(|_| CryptError::Invalid)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    bytes
        .iter()
        .flat_map(|byte| {
            [
                DIGITS[usize::from(byte >> 4)],
                DIGITS[usize::from(byte & 15)],
            ]
        })
        .map(char::from)
        .collect()
}
