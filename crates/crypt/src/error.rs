use athenna_common::{Error, Exception};

/// What can go wrong when encrypting, signing or hashing.
///
/// No message has a key, a value or a password, so they are safe to log.
///
/// # Examples
///
/// ```
/// use athenna_common::Exception;
/// use athenna_crypt::prelude::*;
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
///
/// let error = Crypt::decrypt_string("not encrypted").unwrap_err();
///
/// assert!(matches!(error, CryptError::Invalid));
/// assert_eq!(Exception::from(error).status, 400);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum CryptError {
    /// `APP_KEY` is empty.
    #[error("the application has no key, so it cannot encrypt or sign")]
    #[exception(help = "Set `APP_KEY` in the `.env` file. `Crypt::generate_key()` creates one.")]
    MissingKey,

    /// `APP_KEY`, or one of `APP_PREVIOUS_KEYS`, cannot be used.
    #[error("`{name}` cannot be used: {reason}")]
    #[exception(help = "A key has at least 32 bytes. `Crypt::generate_key()` creates one.")]
    InvalidKey {
        /// The variable, such as `APP_KEY`.
        name: &'static str,
        /// Why, without the key.
        reason: &'static str,
    },

    /// The value was not encrypted by this application, with this purpose, or it was
    /// changed. It is the same error for every case, so it says nothing to who sent it.
    #[error("the value could not be decrypted")]
    #[exception(status = 400)]
    Invalid,

    /// The value was decrypted, but its time is over.
    #[error("the value has expired")]
    #[exception(status = 400)]
    Expired,

    /// The value could not be written as JSON, or the decrypted JSON is not of the type
    /// you asked for. The error of serde is not kept, because it may have the decrypted
    /// value.
    #[error("{reason}")]
    Json {
        /// What happened, without the value.
        reason: &'static str,
    },

    /// The operating system could not create random values.
    #[error("the operating system could not create random values")]
    Random,

    /// The password could not be hashed, such as when `ARGON_MEMORY` is too small.
    #[error("the password could not be hashed: {reason}")]
    #[exception(help = "Check `ARGON_MEMORY`, `ARGON_TIME` and `ARGON_THREADS`.")]
    Hashing {
        /// What happened.
        reason: String,
    },
}
