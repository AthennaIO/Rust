use std::fmt::{self, Debug, Formatter};
use std::sync::OnceLock;

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use athenna_config::{App, Config, section};
use tokio::sync::Semaphore;

use crate::{CryptError, key};

/// The cost of hashing a password with Argon2id, from the variables that Laravel uses.
///
/// The defaults are the ones that OWASP recommends. With `APP_ENV=test`, passwords are
/// hashed with the lowest cost, so the tests stay fast.
///
/// # Examples
///
/// ```
/// use athenna_crypt::Hashing;
/// use athenna_config::prelude::*;
///
/// let hashing = Config::get::<Hashing>();
///
/// assert_eq!((hashing.memory, hashing.time, hashing.threads), (19456, 2, 1));
/// ```
#[section("hashing")]
#[derive(Debug, Clone)]
pub struct Hashing {
    /// The memory of each hash in KiB, from `ARGON_MEMORY`.
    #[env("ARGON_MEMORY", default = 19456)]
    pub memory: u32,

    /// How many times the memory is passed through, from `ARGON_TIME`.
    #[env("ARGON_TIME", default = 2)]
    pub time: u32,

    /// How many lanes it uses, from `ARGON_THREADS`.
    #[env("ARGON_THREADS", default = 1)]
    pub threads: u32,
}

/// Hash passwords with Argon2id. Nobody can read them again, not even with `APP_KEY`.
///
/// Hashing is slow on purpose, so it runs outside the threads that answer requests, and at
/// most one per processor at a time: a hundred logins at once never use a hundred times the
/// memory. Outside of a tokio runtime, it runs in the thread that calls it, without that
/// limit.
///
/// # Examples
///
/// ```
/// use athenna_crypt::prelude::*;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), CryptError> {
/// let hash = Hash::make("my password").await?;
///
/// assert!(Hash::check("my password", &hash).await);
/// assert!(!Hash::check("another one", &hash).await);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Hash;

/// A password hashed by [`Hash::make()`], as the text you save, such as
/// `$argon2id$v=19$m=19456,t=2,p=1$...`.
///
/// It prints as `***`, and it does not implement `Serialize`, so it never reaches a log or
/// a JSON answer by accident.
///
/// # Examples
///
/// ```
/// use athenna_crypt::prelude::*;
///
/// let saved = String::from("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA");
/// let hash = PasswordHash::from(saved);
///
/// assert_eq!(format!("{hash:?}"), "PasswordHash(***)");
/// assert!(hash.as_str().starts_with("$argon2id$"));
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordHash(String);

impl Hash {
    /// Hash a password, with a new random salt.
    ///
    /// # Errors
    ///
    /// [`CryptError::Hashing`] when the cost in [`Hashing`] cannot be used, and
    /// [`CryptError::Random`] when the operating system cannot create random values.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<(), CryptError> {
    /// let first = Hash::make("my password").await?;
    /// let second = Hash::make("my password").await?;
    ///
    /// assert_ne!(first, second);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn make(password: &str) -> Result<PasswordHash, CryptError> {
        let params = params()?;
        let mut salt = [0; SALT];

        key::random(&mut salt)?;

        let password = password.to_string();

        run(move || {
            hasher(params)
                .hash_password_with_salt(password.as_bytes(), &salt)
                .map(|hash| PasswordHash(hash.to_string()))
                .map_err(|error| CryptError::Hashing {
                    reason: error.to_string(),
                })
        })
        .await
        .unwrap_or_else(|| {
            Err(CryptError::Hashing {
                reason: "the runtime stopped before the hash was made".to_string(),
            })
        })
    }

    /// Check if a password is the one of the hash. A hash that is not valid is `false`.
    ///
    /// A hash costs what it says, so one that came from outside could keep every place busy
    /// for hours. A hash that costs more than 8 times the configuration, or the defaults,
    /// is `false` without being checked.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<(), CryptError> {
    /// let hash = Hash::make("my password").await?;
    ///
    /// assert!(Hash::check("my password", &hash).await);
    /// assert!(!Hash::check("my password", &PasswordHash::from("not a hash".to_string())).await);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn check(password: &str, hash: &PasswordHash) -> bool {
        if !affordable(&hash.0) {
            return false;
        }

        let password = password.to_string();
        let hash = hash.0.clone();

        // The cost comes from the hash, so an old one is still checked after a change.
        run(move || {
            Argon2::default()
                .verify_password(password.as_bytes(), hash.as_str())
                .is_ok()
        })
        .await
        .unwrap_or(false)
    }

    /// Check if the hash was made with another cost, or another algorithm, than the one
    /// of [`Hashing`] now. When it was, hash the password again after the login, while you
    /// have it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// # use athenna_config::prelude::*;
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    /// let hash = Hash::make("my password").await?;
    ///
    /// assert!(!Hash::needs_rehash(&hash));
    ///
    /// Config::set("hashing.time", 3)?;
    ///
    /// assert!(Hash::needs_rehash(&hash));
    /// # Ok(())
    /// # }
    /// ```
    pub fn needs_rehash(hash: &PasswordHash) -> bool {
        let Ok(parsed) = argon2::PasswordHash::new(&hash.0) else {
            return true;
        };
        let Ok(used) = Params::try_from(&parsed) else {
            return true;
        };
        let Ok(wanted) = params() else {
            return false;
        };

        parsed.algorithm != Algorithm::Argon2id.ident()
            || parsed.version != Some(u32::from(Version::V0x13))
            || parsed.salt.is_none_or(|salt| salt.as_ref().len() < SALT)
            || parsed
                .hash
                .is_none_or(|output| output.len() != Params::DEFAULT_OUTPUT_LEN)
            || used.m_cost() != wanted.m_cost()
            || used.t_cost() != wanted.t_cost()
            || used.p_cost() != wanted.p_cost()
    }
}

impl PasswordHash {
    /// The text to save.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_crypt::prelude::*;
    /// let hash = PasswordHash::from("$argon2id$v=19$m=8,t=1,p=1$c2FsdA$aGFzaA".to_string());
    ///
    /// assert_eq!(hash.as_str(), "$argon2id$v=19$m=8,t=1,p=1$c2FsdA$aGFzaA");
    /// ```
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for PasswordHash {
    fn from(saved: String) -> Self {
        Self(saved)
    }
}

impl Debug for PasswordHash {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("PasswordHash(***)")
    }
}

/// The bytes of a salt.
const SALT: usize = 16;

/// Check the cost of the configuration, so a value that cannot be used stops the boot.
pub(crate) fn check_config() -> Result<(), CryptError> {
    params().map(|_| ())
}

/// A hash of at most 8 times the cost of the configuration, or of the defaults.
fn affordable(hash: &str) -> bool {
    let Ok(parsed) = argon2::PasswordHash::new(hash) else {
        return false;
    };
    let Ok(used) = Params::try_from(&parsed) else {
        return false;
    };
    let hashing = Config::get::<Hashing>();
    let limit = |configured: u32, default: u32| configured.max(default).saturating_mul(8);

    used.m_cost() <= limit(hashing.memory, Params::DEFAULT_M_COST)
        && used.t_cost() <= limit(hashing.time, Params::DEFAULT_T_COST)
        && used.p_cost() <= limit(hashing.threads, Params::DEFAULT_P_COST)
}

fn params() -> Result<Params, CryptError> {
    let hashing = Config::get::<Hashing>();
    let (memory, time, threads) = if Config::get::<App>().environment.is_test() {
        (Params::MIN_M_COST, Params::MIN_T_COST, Params::MIN_P_COST)
    } else {
        (hashing.memory, hashing.time, hashing.threads)
    };

    Params::new(memory, time, threads, None).map_err(|error| CryptError::Hashing {
        reason: error.to_string(),
    })
}

fn hasher(params: Params) -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Run outside the threads that answer requests, with at most one hash per processor.
/// `None` when the runtime stopped before the work ended.
async fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    static RUNNING: OnceLock<Semaphore> = OnceLock::new();

    if tokio::runtime::Handle::try_current().is_err() {
        return Some(work());
    }

    let running = RUNNING.get_or_init(|| {
        Semaphore::new(std::thread::available_parallelism().map_or(1, usize::from))
    });
    // The semaphore is never closed, so the permit always comes.
    let permit = running.acquire().await.ok();

    // The permit goes with the work: a request that gives up stops waiting, but its hash
    // keeps running, and it keeps its place until it ends.
    let done = tokio::task::spawn_blocking(move || {
        let _permit = permit;

        work()
    })
    .await;

    match done {
        Ok(result) => Some(result),
        Err(error) => match error.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(_) => None,
        },
    }
}
