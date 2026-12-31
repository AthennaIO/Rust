//! Encrypt, sign and hash values with the key of the application.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io). It works like
//! Laravel: the key of the application, `APP_KEY`, encrypts and signs, and passwords are
//! hashed without it.
//!
//! - [`Crypt`] encrypts what has to be read again, such as the token of an API, and signs
//!   what has to be found without being saved, such as a code sent by email.
//! - [`Hash`](struct@Hash) hashes passwords, which nobody can read again.
//!
//! ```
//! use athenna_crypt::prelude::*;
//! # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
//!
//! let token = Crypt::encrypt_string("the token of an API")?;
//!
//! assert_eq!(Crypt::decrypt_string(&token)?, "the token of an API");
//! # Ok::<(), CryptError>(())
//! ```
//!
//! # Signatures
//!
//! | To | Use |
//! | --- | --- |
//! | Sign a value with `APP_KEY` | [`Crypt::hmac()`] |
//! | Sign a value with another key | [`Crypt::hmac_with()`] |
//! | Sign with a prefix | `format!("{prefix}{}", Crypt::hmac(value)?)` |
//! | Check a signature | [`Crypt::verify_hmac()`], in constant time |
//!
//! Without `APP_KEY`, what uses it fails with [`CryptError::MissingKey`].

extern crate self as athenna_crypt;

mod crypt;
mod error;
#[doc(hidden)]
pub mod framework;
mod hash;
mod key;
mod provider;
mod seal;

pub use crypt::{Crypt, Purpose};
pub use error::CryptError;
pub use hash::{Hash, Hashing, PasswordHash};
pub use provider::CryptProvider;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{Crypt, CryptError, Hash, PasswordHash};
}
