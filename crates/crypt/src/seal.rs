//! The format of an encrypted value, version 1:
//!
//! `base64url(version | nonce | AES-256-GCM(expires | value))`
//!
//! - `version` is one byte, so another format may come later. It is also authenticated.
//! - `nonce` has 12 random bytes of the operating system, new for each value.
//! - `expires` has 8 bytes, the milliseconds since 1970 when the value expires, or 0.
//! - The tag of 16 bytes at the end refuses a value that was changed.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::CryptError;
use crate::key;

const VERSION: u8 = 1;
const NONCE: usize = 12;
const EXPIRES: usize = 8;
const TAG: usize = 16;

/// What was encrypted. Each kind has a key of its own, so a text that someone chose is
/// never decrypted as a struct.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    Text,
    Json,
}

/// The use of a value: its kind, and the default use or a purpose. The kind comes first and
/// has no `:`, so two uses never give the same text.
pub(crate) fn info(kind: Kind, purpose: Option<&str>) -> String {
    let kind = match kind {
        Kind::Text => "text",
        Kind::Json => "json",
    };

    match purpose {
        Some(purpose) => format!("athenna:crypt:v1:{kind}:purpose:{purpose}"),
        None => format!("athenna:crypt:v1:{kind}"),
    }
}

/// Encrypt bytes with the current key. `context` is authenticated and not written, so the
/// value only opens with the same one, as the name of a cookie.
pub(crate) fn seal(
    info: &str,
    context: &[u8],
    expires_in: Option<Duration>,
    value: &[u8],
) -> Result<String, CryptError> {
    let keys = key::all()?;
    let current = keys.first().ok_or(CryptError::MissingKey)?;
    let cipher = cipher(current, info)?;
    // Rounded up, so a time shorter than a millisecond is not lost. Without a clock, the
    // value is born expired.
    let expires = expires_in.map_or(0, |time| {
        now().unwrap_or(0).saturating_add(millis(time)).max(1)
    });
    let mut nonce = [0; NONCE];

    key::random(&mut nonce)?;

    let mut message = Vec::with_capacity(EXPIRES + value.len());

    message.extend_from_slice(&expires.to_be_bytes());
    message.extend_from_slice(value);

    let aad = aad(context);
    let payload = Payload {
        msg: &message,
        aad: &aad,
    };
    let encrypted = cipher
        .encrypt(&Nonce::from(nonce), payload)
        .map_err(|_| CryptError::Invalid)?;
    let mut sealed = Vec::with_capacity(1 + NONCE + encrypted.len());

    sealed.push(VERSION);
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&encrypted);

    Ok(URL_SAFE_NO_PAD.encode(sealed))
}

/// Decrypt with the current key, or with a previous one, with the `context` of `seal()`.
pub(crate) fn open(info: &str, context: &[u8], text: &str) -> Result<Vec<u8>, CryptError> {
    // First, so a key that cannot be used is never hidden by a text that is not valid.
    let keys = key::all()?;
    let sealed = URL_SAFE_NO_PAD
        .decode(text)
        .map_err(|_| CryptError::Invalid)?;

    if sealed.len() < 1 + NONCE + TAG + EXPIRES || sealed.first() != Some(&VERSION) {
        return Err(CryptError::Invalid);
    }

    let (nonce, encrypted) = sealed
        .get(1..)
        .and_then(|rest| rest.split_at_checked(NONCE))
        .ok_or(CryptError::Invalid)?;
    let nonce: [u8; NONCE] = nonce.try_into().map_err(|_| CryptError::Invalid)?;
    let mut message = None;
    let aad = aad(context);

    for key in &keys {
        let payload = Payload {
            msg: encrypted,
            aad: &aad,
        };

        if let Ok(opened) = cipher(key, info)?.decrypt(&Nonce::from(nonce), payload) {
            message = Some(opened);
            break;
        }
    }

    let mut message = message.ok_or(CryptError::Invalid)?;
    let expires: [u8; EXPIRES] = message
        .get(..EXPIRES)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(CryptError::Invalid)?;
    let expires = u64::from_be_bytes(expires);

    // Only after the tag proved that the value is ours, so the time says nothing to others.
    // Without a clock, nothing that expires is accepted.
    if expires != 0 && now().is_none_or(|now| now >= expires) {
        return Err(CryptError::Expired);
    }

    Ok(message.split_off(EXPIRES))
}

/// The version, authenticated so another format may come later, and the context.
fn aad(context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(1 + context.len());

    aad.push(VERSION);
    aad.extend_from_slice(context);
    aad
}

fn cipher(key: &athenna_common::Secret<Vec<u8>>, info: &str) -> Result<Aes256Gcm, CryptError> {
    let derived = key::derive(key, info)?;

    Ok(Aes256Gcm::new(&Key::<Aes256Gcm>::from(derived)))
}

fn now() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(millis)
}

/// The milliseconds of a time, rounded up.
fn millis(time: Duration) -> u64 {
    let rest = u128::from(!time.subsec_nanos().is_multiple_of(1_000_000));

    u64::try_from(time.as_millis() + rest).unwrap_or(u64::MAX)
}
