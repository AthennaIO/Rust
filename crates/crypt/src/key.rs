//! The keys of the application, read from the configuration on each use, so a test that
//! changes `APP_KEY` with `Config::set()` sees it at once.

use athenna_common::Secret;
use athenna_config::{App, Config};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hkdf::Hkdf;
use sha2::Sha256;

use crate::CryptError;

/// The fewest bytes that a key may have.
pub(crate) const MIN_BYTES: usize = 32;

/// A key that encrypts, created from `APP_KEY` for one use.
pub(crate) type Derived = [u8; 32];

/// The text of `APP_KEY`, checked.
pub(crate) fn text() -> Result<Secret<String>, CryptError> {
    let app = Config::get::<App>();
    let key = app
        .key
        .clone()
        .filter(|key| !key.expose().is_empty())
        .ok_or(CryptError::MissingKey)?;

    bytes("APP_KEY", key.expose())?;

    Ok(key)
}

/// The bytes of `APP_KEY` and then of each of `APP_PREVIOUS_KEYS`.
pub(crate) fn all() -> Result<Vec<Secret<Vec<u8>>>, CryptError> {
    let current = text()?;
    let mut keys = vec![bytes("APP_KEY", current.expose())?];

    keys.extend(previous()?);

    Ok(keys)
}

/// Check the keys that are set. An empty `APP_KEY` is not a problem until it is used, but
/// the previous keys are always checked.
pub(crate) fn check() -> Result<(), CryptError> {
    match text() {
        Ok(_) | Err(CryptError::MissingKey) => previous().map(|_| ()),
        Err(error) => Err(error),
    }
}

fn previous() -> Result<Vec<Secret<Vec<u8>>>, CryptError> {
    Config::get::<App>()
        .previous_keys
        .iter()
        .map(|key| bytes("APP_PREVIOUS_KEYS", key.expose()))
        .collect()
}

/// The bytes of a key: `base64:` is decoded, as Laravel does, and any other text is used as
/// it is.
fn bytes(name: &'static str, text: &str) -> Result<Secret<Vec<u8>>, CryptError> {
    let bytes = match text.strip_prefix("base64:") {
        Some(encoded) => STANDARD
            .decode(encoded)
            .map_err(|_| CryptError::InvalidKey {
                name,
                reason: "the text after `base64:` is not valid base64",
            })?,
        None => text.as_bytes().to_vec(),
    };

    if bytes.len() < MIN_BYTES {
        return Err(CryptError::InvalidKey {
            name,
            reason: "it has less than 32 bytes",
        });
    }

    Ok(Secret::new(bytes))
}

/// A key of its own for one use, so two uses never share a key. HKDF with SHA-256 also
/// turns a key of text into one with the strength of all of its bytes.
pub(crate) fn derive(key: &Secret<Vec<u8>>, info: &str) -> Result<Derived, CryptError> {
    let mut derived = [0; 32];

    Hkdf::<Sha256>::new(None, key.expose())
        .expand(info.as_bytes(), &mut derived)
        .map_err(|_| CryptError::Invalid)?;

    Ok(derived)
}

/// Fill the list with random bytes of the operating system.
pub(crate) fn random(bytes: &mut [u8]) -> Result<(), CryptError> {
    getrandom::fill(bytes).map_err(|_| CryptError::Random)
}
