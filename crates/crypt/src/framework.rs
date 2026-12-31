//! What the other crates of Athenna use to encrypt with keys of their own, as the cookies
//! of `http`. A project uses [`Crypt`](crate::Crypt) instead.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use percent_encoding::percent_decode_str;

use crate::{Crypt, CryptError, key, seal};

/// The texts of HKDF of `Crypt`, which no other use may take.
const RESERVED: &str = "athenna:crypt:";

/// Encrypt bytes with a key derived from `APP_KEY` for `info`, as `athenna:http:v1:cookie`.
/// `context` is authenticated and not written, so the value only opens with the same one,
/// as the name of a cookie.
///
/// # Errors
///
/// `CryptError::Invalid` for an `info` of `Crypt`, which starts with `athenna:crypt:`, and
/// the errors of the key.
///
/// # Examples
///
/// ```no_run
/// use athenna_crypt::framework;
///
/// let value = framework::seal("athenna:http:v1:cookie", b"theme", None, b"dark")?;
///
/// assert_eq!(framework::open("athenna:http:v1:cookie", b"theme", &value)?, b"dark");
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn seal(
    info: &str,
    context: &[u8],
    expires_in: Option<Duration>,
    value: &[u8],
) -> Result<String, CryptError> {
    allowed(info)?;
    seal::seal(info, context, expires_in, value)
}

/// Decrypt what [`seal()`] encrypted, with the current key or a previous one.
///
/// # Errors
///
/// `CryptError::Invalid` for a value that was changed, of another key, `info` or
/// `context`, `CryptError::Expired` for one that expired, and the errors of the key.
///
/// # Examples
///
/// ```no_run
/// use athenna_crypt::framework;
///
/// let value = framework::seal("athenna:http:v1:cookie", b"theme", None, b"dark")?;
///
/// assert!(framework::open("athenna:http:v1:cookie", b"tour", &value).is_err());
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn open(info: &str, context: &[u8], text: &str) -> Result<Vec<u8>, CryptError> {
    allowed(info)?;
    seal::open(info, context, text)
}

/// Sign bytes with HMAC-SHA256 and a key derived from `APP_KEY` for `info`, as
/// `athenna:http:v1:signed-url`, in hexadecimal.
///
/// # Errors
///
/// `CryptError::Invalid` for an `info` of `Crypt`, which starts with `athenna:crypt:`, and
/// the errors of the key.
///
/// # Examples
///
/// ```
/// use athenna_crypt::framework;
///
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
/// let signature = framework::sign("athenna:http:v1:signed-url", b"/unsubscribe/7")?;
///
/// assert_eq!(signature.len(), 64);
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn sign(info: &str, value: &[u8]) -> Result<String, CryptError> {
    allowed(info)?;

    let keys = key::all()?;
    let current = keys.first().ok_or(CryptError::MissingKey)?;

    Ok(Crypt::hmac_with(key::derive(current, info)?, value))
}

/// Check, in constant time, that a signature of [`sign()`] is of the bytes, with the
/// current key or a previous one.
///
/// # Errors
///
/// `CryptError::Invalid` for an `info` of `Crypt`, which starts with `athenna:crypt:`, and
/// the errors of the key.
///
/// # Examples
///
/// ```
/// use athenna_crypt::framework;
///
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
/// let signature = framework::sign("athenna:http:v1:signed-url", b"/unsubscribe/7")?;
///
/// assert!(framework::verify("athenna:http:v1:signed-url", b"/unsubscribe/7", &signature)?);
/// assert!(!framework::verify("athenna:http:v1:signed-url", b"/unsubscribe/8", &signature)?);
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn verify(info: &str, value: &[u8], signature: &str) -> Result<bool, CryptError> {
    allowed(info)?;

    let mut valid = false;

    // Every key, so the time does not tell which one signed.
    for key in key::all()? {
        valid |= Crypt::equals(signature, Crypt::hmac_with(key::derive(&key, info)?, value));
    }

    Ok(valid)
}

/// Why [`check_url()`] refuses a URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignedUrlError {
    /// The signature is missing, twice, or of another URL.
    Incorrect,
    /// The URL expired.
    Expired,
    /// `APP_KEY` cannot be used, so nothing was checked.
    Key(CryptError),
}

/// Sign a path with its query, as `/unsubscribe/7?list=news`, adding `expires`, in seconds
/// since 1970, when given, and then `signature`, the HMAC-SHA256 of all before it with a
/// key derived from `APP_KEY` for `info`. The host is not signed, so a proxy with `https`
/// does not break the URL.
///
/// # Errors
///
/// `CryptError::Invalid` for an `info` of `Crypt`, which starts with `athenna:crypt:`, and
/// the errors of the key.
///
/// # Examples
///
/// ```
/// use athenna_crypt::framework;
///
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
/// let url = framework::sign_url("athenna:http:v1:signed-url", "/unsubscribe/7?list=news", None)?;
///
/// assert!(url.starts_with("/unsubscribe/7?list=news&signature="));
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn sign_url(
    info: &str,
    path_and_query: &str,
    expires_at: Option<u64>,
) -> Result<String, CryptError> {
    let mut url = path_and_query.to_string();

    if let Some(expires_at) = expires_at {
        append(&mut url, &format!("expires={expires_at}"));
    }

    let signature = sign(info, url.as_bytes())?;

    append(&mut url, &format!("signature={signature}"));

    Ok(url)
}

/// Add a pair to the query of a URL.
fn append(url: &mut String, pair: &str) {
    url.push(if url.contains('?') { '&' } else { '?' });
    url.push_str(pair);
}

/// Check a URL of [`sign_url()`] as it came, its path and query not parsed, so its order
/// and its encoding are the ones signed. It leaves out the pair `signature` and the names
/// to ignore, with their brackets, as `utm_source` that mail clients add, which anybody may
/// change. It gives the other pairs, decoded, for what the URL asks, as a type.
///
/// # Errors
///
/// [`SignedUrlError::Incorrect`] for a URL without its signature, with two, or changed,
/// [`SignedUrlError::Expired`] for one whose `expires` passed, and
/// [`SignedUrlError::Key`] when `APP_KEY` cannot be used.
///
/// # Examples
///
/// ```
/// use athenna_crypt::framework::{self, SignedUrlError};
///
/// # athenna_config::Env::set("APP_KEY", "base64:QXRoZW5uYUlzQVRlc3RLZXlXaXRoMzJCeXRlc09LISE=");
/// const INFO: &str = "athenna:http:v1:signed-url";
///
/// let url = framework::sign_url(INFO, "/unsubscribe/7?list=news", None)?;
/// let (path, query) = url.split_once('?').unwrap();
///
/// assert!(framework::check_url(INFO, path, Some(query), &[]).is_ok());
/// assert_eq!(
///     framework::check_url(INFO, "/unsubscribe/8", Some(query), &[]),
///     Err(SignedUrlError::Incorrect)
/// );
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn check_url(
    info: &str,
    path: &str,
    query: Option<&str>,
    ignore: &[&str],
) -> Result<Vec<(String, String)>, SignedUrlError> {
    let mut signature = None;
    let mut expires = None;
    let mut kept = Vec::new();
    let mut pairs = Vec::new();

    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode(key);
        let base = key.split('[').next().unwrap_or(&key);

        if key == "signature" {
            if signature.is_some() {
                return Err(SignedUrlError::Incorrect);
            }

            signature = Some(value);
            continue;
        }

        if ignore.iter().any(|name| name.trim() == base) {
            continue;
        }

        if key == "expires" {
            expires = Some(value);
        } else {
            pairs.push((key.clone(), decode(value)));
        }

        kept.push(pair);
    }

    let mut url = path.to_string();

    if !kept.is_empty() {
        url.push('?');
        url.push_str(&kept.join("&"));
    }

    let signature = signature.ok_or(SignedUrlError::Incorrect)?;

    match verify(info, url.as_bytes(), signature) {
        Ok(true) => {}
        Ok(false) => return Err(SignedUrlError::Incorrect),
        Err(error) => return Err(SignedUrlError::Key(error)),
    }

    if let Some(expires) = expires {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        match expires.parse::<u64>() {
            Ok(expires) if now <= expires => {}
            Ok(_) => return Err(SignedUrlError::Expired),
            Err(_) => return Err(SignedUrlError::Incorrect),
        }
    }

    Ok(pairs)
}

/// A part of a query, decoded, with `+` as a space.
fn decode(text: &str) -> String {
    percent_decode_str(&text.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

/// Fill the list with random bytes of the operating system, as for the id of a session.
///
/// # Errors
///
/// `CryptError::Random` when the operating system gives no random bytes.
///
/// # Examples
///
/// ```
/// use athenna_crypt::framework;
///
/// let mut id = [0; 30];
///
/// framework::random(&mut id)?;
/// # Ok::<(), athenna_crypt::CryptError>(())
/// ```
pub fn random(bytes: &mut [u8]) -> Result<(), CryptError> {
    key::random(bytes)
}

fn allowed(info: &str) -> Result<(), CryptError> {
    if info.starts_with(RESERVED) {
        return Err(CryptError::Invalid);
    }

    Ok(())
}
