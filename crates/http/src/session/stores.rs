//! The stores of sessions that Athenna has: `memory`, `file` and `cache`. The store
//! `cookie` keeps the session in the cookie itself, so it is not here.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use athenna_common::{Exception, Path, Result};

use super::store::{Identity, SessionStore, Write};

/// The most sessions that `memory` keeps. Past it, the expired ones go away first, then
/// the ones idle for the longest time.
const MAX_MEMORY: usize = 100_000;

/// The sessions of `memory`, shared by every request of the process.
static MEMORY: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(Mutex::default);

fn memory() -> MutexGuard<'static, HashMap<String, (String, Instant)>> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the sessions in the memory of the process, as for the tests. They go away when
/// the process ends, and other servers do not see them.
pub(crate) struct MemoryStore;

impl SessionStore for MemoryStore {
    async fn read(&self, id: &str, lifetime: Duration) -> Result<Option<String>> {
        let mut sessions = memory();

        match sessions.get(id) {
            Some((payload, touched)) if touched.elapsed() <= lifetime => Ok(Some(payload.clone())),
            Some(_) => {
                sessions.remove(id);
                Ok(None)
            }
            None => Ok(None),
        }
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        lifetime: Duration,
        _: &Identity,
        write: Write,
    ) -> Result<()> {
        let mut sessions = memory();

        if write == Write::Existing && !sessions.contains_key(id) {
            return Ok(());
        }

        if !sessions.contains_key(id) {
            make_room(&mut sessions, lifetime, MAX_MEMORY);
        }

        sessions.insert(id.to_string(), (payload, Instant::now()));

        Ok(())
    }

    async fn destroy(&self, id: &str) -> Result<()> {
        memory().remove(id);

        Ok(())
    }

    async fn collect_garbage(&self, lifetime: Duration) -> Result<()> {
        memory().retain(|_, (_, touched)| touched.elapsed() <= lifetime);

        Ok(())
    }
}

/// Make room for one more session when there are `max`: the expired ones go away, then a
/// tenth of the most idle, so a flood of new sessions does not go through every one of
/// them each time.
fn make_room(sessions: &mut HashMap<String, (String, Instant)>, lifetime: Duration, max: usize) {
    if sessions.len() < max {
        return;
    }

    sessions.retain(|_, (_, touched)| touched.elapsed() <= lifetime);

    if sessions.len() < max {
        return;
    }

    let mut times: Vec<Instant> = sessions.values().map(|(_, touched)| *touched).collect();
    let cut = (max / 10).max(1).min(times.len() - 1);
    let (_, oldest_kept, _) = times.select_nth_unstable(cut);
    let oldest_kept = *oldest_kept;

    sessions.retain(|_, (_, touched)| *touched >= oldest_kept);
}

/// Tell if a file of the folder is one of the sessions, or a session being written, so
/// the cleaning never touches the other files, as a `.gitignore`.
fn is_session_file(name: &str) -> bool {
    let id = name
        .strip_prefix('.')
        .and_then(|rest| rest.split_once('.'))
        .map_or(name, |(id, _)| id);

    super::is_id(id)
}

/// Keeps each session in a file of its own, named by its id, in `http.session.dir`, or
/// `storage/framework/sessions`. Only the user of the process reads them.
pub(crate) struct FileStore {
    pub(crate) dir: Option<PathBuf>,
}

impl FileStore {
    fn dir(&self) -> PathBuf {
        self.dir
            .clone()
            .unwrap_or_else(|| Path::storage("framework/sessions"))
    }

    /// The file of an id. The ids are checked before, so they are only letters and digits.
    fn file(&self, id: &str) -> PathBuf {
        self.dir().join(id)
    }
}

impl SessionStore for FileStore {
    async fn read(&self, id: &str, lifetime: Duration) -> Result<Option<String>> {
        let file = self.file(id);
        let modified = match tokio::fs::metadata(&file).await {
            Ok(metadata) => metadata.modified().map_err(failed)?,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed(error)),
        };

        if SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default()
            > lifetime
        {
            return Ok(None);
        }

        match tokio::fs::read_to_string(&file).await {
            Ok(payload) => Ok(Some(payload)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        _: Duration,
        _: &Identity,
        write: Write,
    ) -> Result<()> {
        let dir = self.dir();
        let file = self.file(id);

        if write == Write::Existing && !tokio::fs::try_exists(&file).await.unwrap_or(false) {
            return Ok(());
        }

        let temporary = dir.join(format!(".{id}.{}", uuid::Uuid::new_v4().simple()));

        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            create_private_dir(&dir)?;
            write_private(&temporary, payload.as_bytes())?;

            // A reader never sees half of a session.
            std::fs::rename(&temporary, &file).inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })
        })
        .await
        .map_err(|error| Exception::new(format!("The session could not be saved: {error}")))?
        .map_err(failed)
    }

    async fn destroy(&self, id: &str) -> Result<()> {
        match tokio::fs::remove_file(self.file(id)).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }

    async fn collect_garbage(&self, lifetime: Duration) -> Result<()> {
        let dir = self.dir();

        tokio::task::spawn_blocking(move || {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return;
            };
            let now = SystemTime::now();

            for entry in entries.flatten() {
                let old = entry
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .is_ok_and(|modified| {
                        now.duration_since(modified).unwrap_or_default() > lifetime
                    });

                if old
                    && entry.file_type().is_ok_and(|kind| kind.is_file())
                    && entry.file_name().to_str().is_some_and(is_session_file)
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        })
        .await
        .map_err(|error| Exception::new(format!("The old sessions were not deleted: {error}")))
    }
}

fn failed(error: std::io::Error) -> Exception {
    Exception::new(format!("The file of the session failed: {error}"))
}

#[cfg(unix)]
fn create_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;

    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

#[cfg(unix)]
fn write_private(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;

    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)?
        .write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(file: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(file, bytes)
}

/// Keeps the sessions in a store of `cache`, as Redis, which expires them alone. A store
/// of its own keeps them apart from the values of the application, so emptying the cache
/// signs nobody out.
#[cfg(feature = "cache")]
pub(crate) struct CacheStore {
    pub(crate) store: Option<String>,
}

#[cfg(feature = "cache")]
impl CacheStore {
    fn store(&self) -> Result<athenna_cache::Store> {
        let name = self.store.clone().unwrap_or_else(|| {
            athenna_config::Config::get::<athenna_cache::CacheConfig>()
                .default
                .clone()
        });
        let store = athenna_cache::Cache::store(&name).map_err(|error| {
            Exception::new(format!(
                "The sessions are kept in the store `{name}` of cache: {error}"
            ))
        })?;

        // A store that is off keeps nothing, so every request would start a new session.
        if store.config().enabled == Some(false) {
            return Err(Exception::new(format!(
                "The sessions are kept in the store `{name}` of cache, which is off."
            )));
        }

        Ok(store)
    }

    fn key(id: &str) -> String {
        format!("athenna:session:{id}")
    }
}

#[cfg(feature = "cache")]
impl SessionStore for CacheStore {
    async fn read(&self, id: &str, _: Duration) -> Result<Option<String>> {
        match self.store()?.get::<String>(&Self::key(id)).await {
            Ok(payload) => Ok(payload),
            // Its error has the key, with the id, which no log may have.
            Err(athenna_cache::CacheError::Decode { .. }) => Err(Exception::new(
                "A session of the store of cache is not a text: another value took its key.",
            )),
            Err(error) => Err(error.into()),
        }
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        lifetime: Duration,
        _: &Identity,
        write: Write,
    ) -> Result<()> {
        let store = self.store()?;
        let key = Self::key(id);

        if write == Write::Existing && !store.has(&key).await? {
            return Ok(());
        }

        store.set(&key, payload).ttl(lifetime).await?;

        Ok(())
    }

    async fn destroy(&self, id: &str) -> Result<()> {
        Ok(self.store()?.delete(&Self::key(id)).await?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use super::{is_session_file, make_room};

    #[test]
    fn a_full_memory_drops_the_expired_sessions_then_the_most_idle() {
        let now = Instant::now();
        let mut sessions: HashMap<String, (String, Instant)> = (0..20)
            .map(|at| {
                let touched = now.checked_sub(Duration::from_secs(100 - at)).unwrap();

                (format!("{at}"), (String::new(), touched))
            })
            .collect();

        // Room already.
        make_room(&mut sessions, Duration::from_secs(1000), 30);
        assert_eq!(sessions.len(), 20);

        // The expired ones, idle for more than 90 seconds, are enough.
        make_room(&mut sessions, Duration::from_millis(90_500), 20);
        assert_eq!(sessions.len(), 10);
        assert!(!sessions.contains_key("0") && sessions.contains_key("10"));

        // None expired: the most idle go.
        make_room(&mut sessions, Duration::from_secs(1000), 10);
        assert_eq!(sessions.len(), 9);
        assert!(!sessions.contains_key("10") && sessions.contains_key("19"));
    }

    #[test]
    fn the_cleaning_of_the_files_touches_only_sessions() {
        let id = "a".repeat(40);

        assert!(is_session_file(&id));
        assert!(is_session_file(&format!(
            ".{id}.0f8fad5bd9cb469fa16570867728950e"
        )));
        assert!(!is_session_file(".gitignore"));
        assert!(!is_session_file(".gitkeep"));
        assert!(!is_session_file("notes.txt"));
        assert!(!is_session_file(&"a".repeat(41)));
    }
}
