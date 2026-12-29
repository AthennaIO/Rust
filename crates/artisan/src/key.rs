//! The command `key:generate`.

use std::io::Write;
use std::path::{Path as StdPath, PathBuf};

use athenna_common::{Path, Result};
use athenna_config::Env;
use athenna_crypt::Crypt;

use crate::{ArtisanError, Command, command};

/// Set the application key.
///
/// It writes a new key of `Crypt::generate_key()` to `APP_KEY` in the `.env` file of the
/// environment, as `.env.test` with `--env test`, when that file exists, and in `.env`
/// otherwise. When `.env` does not exist, it creates it from `.env.example`. The rest of
/// the file stays as it was, and the key is never written to the terminal, unless
/// `--show`.
///
/// # Examples
///
/// ```shell
/// cargo artisan key:generate             # writes `.env`
/// cargo artisan key:generate --env test  # writes `.env.test`, when it exists
/// cargo artisan key:generate --force     # replaces a key that is already set
/// ./app key:generate --show              # only shows a new key, as on a server
/// ```
#[command("key:generate")]
pub struct KeyGenerateCommand {
    /// Only show the key, without changing any file.
    #[opt]
    show: bool,

    /// Replace the key that is already set.
    #[opt]
    force: bool,
}

impl Command for KeyGenerateCommand {
    async fn handle(&mut self) -> Result<()> {
        let key = Crypt::generate_key()?;

        // Straight to the terminal: the channel `console` of a project may be a file.
        if self.show {
            writeln!(std::io::stdout().lock(), "{}", key.expose())?;

            return Ok(());
        }

        let file = Env::file();
        let file = match file.is_file() {
            true => file,
            false => Path::pwd(".env"),
        };

        write_key(&file, &Path::pwd(".env.example"), key.expose(), self.force)?;
        Env::set("APP_KEY", key.expose());

        self.logger.success("Application key set successfully.");

        Ok(())
    }
}

/// Write the key to `APP_KEY` in the file, and keep the rest of it. A missing file starts
/// as a copy of the example, or empty without one, and its key is always replaced. A line
/// `APP_KEY=` is added when the file has none.
///
/// # Errors
///
/// [`ArtisanError::KeyAlreadySet`] when the file has a key and `force` is `false`, or the
/// error of the system when a file cannot be read or written.
pub(crate) fn write_key(file: &StdPath, example: &StdPath, key: &str, force: bool) -> Result<()> {
    let exists = file.is_file();
    // A link is followed, so the file it points to changes, and the link stays.
    let file = match exists {
        true => std::fs::canonicalize(file)?,
        false => file.to_path_buf(),
    };
    let text = match (exists, example.is_file()) {
        (true, _) => std::fs::read_to_string(&file)?,
        (false, true) => std::fs::read_to_string(example)?,
        (false, false) => String::new(),
    };
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let line = format!("APP_KEY={key}");
    let found = lines.iter().rposition(|line| value_of_key(line).is_some());

    match found {
        Some(index) => {
            let current = value_of_key(lines[index]).unwrap_or_default();

            if exists && is_set(current) && !force {
                return Err(ArtisanError::KeyAlreadySet.into());
            }

            let ending = if lines[index].ends_with("\r\n") {
                "\r\n"
            } else if lines[index].ends_with('\n') {
                "\n"
            } else {
                ""
            };
            let export = if lines[index].trim_start().starts_with("export") {
                "export "
            } else {
                ""
            };
            let replaced = format!("{export}{line}{ending}");

            let mut text = String::with_capacity(text.len() + key.len());

            for (position, original) in lines.iter().enumerate() {
                text.push_str(if position == index {
                    &replaced
                } else {
                    original
                });
            }

            Ok(save(&file, exists, &text)?)
        }
        None => {
            let separator = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            let appended = format!("{separator}{line}\n");

            lines.push(&appended);

            Ok(save(&file, exists, &lines.concat())?)
        }
    }
}

/// The value of a line `APP_KEY=value`, with an optional `export`, as `.env` reads it.
fn value_of_key(line: &str) -> Option<&str> {
    let rest = line.trim_start();
    let rest = match rest.strip_prefix("export") {
        Some(after) if after.starts_with([' ', '\t']) => after.trim_start(),
        _ => rest,
    };
    let rest = rest.strip_prefix("APP_KEY")?;

    match rest.trim_start_matches([' ', '\t']).strip_prefix('=') {
        Some(value) => Some(value),
        None => rest
            .strip_prefix(':')
            .filter(|value| value.starts_with([' ', '\t'])),
    }
}

/// Whether a value of `.env` has a text: in quotes, or before a `#`.
fn is_set(value: &str) -> bool {
    let value = value.trim();

    match value.chars().next() {
        Some(quote @ ('"' | '\'' | '`')) => value[1..]
            .split(quote)
            .next()
            .is_some_and(|inside| !inside.is_empty()),
        _ => !value
            .split('#')
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty(),
    }
}

/// Write the text in a new file of the same folder, then put it in the place of the file,
/// so a failure never leaves the file cut. The new file keeps the permissions of the old.
fn save(file: &StdPath, exists: bool, text: &str) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or_else(|| StdPath::new("."));
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary: PathBuf = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let written = (|| {
        let mut created = std::fs::File::create(&temporary)?;

        if exists {
            created.set_permissions(std::fs::metadata(file)?.permissions())?;
        }

        created.write_all(text.as_bytes())?;
        created.sync_all()?;

        std::fs::rename(&temporary, file)
    })();

    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }

    written
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_value_of_the_line_is_found() {
        assert_eq!(value_of_key("APP_KEY=abc\n"), Some("abc\n"));
        assert_eq!(value_of_key("export APP_KEY = abc"), Some(" abc"));
        assert_eq!(value_of_key("APP_KEY: abc"), Some(" abc"));
        assert_eq!(value_of_key("  APP_KEY="), Some(""));
        assert_eq!(value_of_key("# APP_KEY=abc"), None);
        assert_eq!(value_of_key("APP_KEYS=abc"), None);
        assert_eq!(value_of_key("exportAPP_KEY=abc"), None);
    }

    /// A new folder for one test.
    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("athenna-key-{}-{name}", std::process::id()));

        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();

        folder
    }

    /// Write the key in the `.env` of the folder, with the `.env` and the `.env.example`
    /// given, and give the error code and the new `.env`.
    fn write(
        name: &str,
        env: Option<&str>,
        example: Option<&str>,
        force: bool,
    ) -> (String, String) {
        let folder = folder(name);

        if let Some(env) = env {
            std::fs::write(folder.join(".env"), env).unwrap();
        }
        if let Some(example) = example {
            std::fs::write(folder.join(".env.example"), example).unwrap();
        }

        let code = write_key(
            &folder.join(".env"),
            &folder.join(".env.example"),
            "base64:K+/=",
            force,
        )
        .err()
        .map(|error| error.code.clone())
        .unwrap_or_default();
        let text = std::fs::read_to_string(folder.join(".env")).unwrap_or_default();

        std::fs::remove_dir_all(&folder).unwrap();

        (code, text)
    }

    #[test]
    fn without_a_file_it_copies_the_example() {
        let (code, text) = write(
            "example",
            None,
            Some("APP_NAME=Athenna\nAPP_KEY=\nPORT=3000\n"),
            false,
        );

        assert_eq!(code, "");
        assert_eq!(text, "APP_NAME=Athenna\nAPP_KEY=base64:K+/=\nPORT=3000\n");
    }

    #[test]
    fn without_a_file_and_an_example_it_writes_the_key_alone() {
        assert_eq!(
            write("alone", None, None, false),
            (String::new(), "APP_KEY=base64:K+/=\n".to_string())
        );
    }

    #[test]
    fn the_key_of_the_example_is_replaced() {
        let (code, text) = write(
            "example-key",
            None,
            Some("APP_KEY=base64:example=\n"),
            false,
        );

        assert_eq!(code, "");
        assert_eq!(text, "APP_KEY=base64:K+/=\n");
    }

    #[test]
    fn a_key_is_added_when_the_file_has_none() {
        let (_, text) = write("added", Some("APP_NAME=Athenna"), None, false);

        assert_eq!(text, "APP_NAME=Athenna\nAPP_KEY=base64:K+/=\n");
    }

    #[test]
    fn a_commented_key_stays_as_it_is() {
        let (_, text) = write("commented", Some("# APP_KEY=old\n"), None, false);

        assert_eq!(text, "# APP_KEY=old\nAPP_KEY=base64:K+/=\n");
    }

    #[test]
    fn a_key_that_is_set_is_kept_without_force() {
        let env = "APP_KEY=\"base64:old=\"\nPORT=3000\n";

        assert_eq!(
            write("kept", Some(env), None, false),
            ("E_KEY_ALREADY_SET".to_string(), env.to_string())
        );
    }

    #[test]
    fn force_replaces_only_the_line_of_the_key() {
        let env = "APP_NAME=Athenna\r\nexport APP_KEY = base64:old= # the key\r\nPORT=3000";
        let (code, text) = write("force", Some(env), Some("APP_KEY=\n"), true);

        assert_eq!(code, "");
        assert_eq!(
            text,
            "APP_NAME=Athenna\r\nexport APP_KEY=base64:K+/=\r\nPORT=3000"
        );
    }

    #[test]
    fn the_last_key_is_the_one_that_counts() {
        let (code, text) = write("last", Some("APP_KEY=old\nAPP_KEY=\n"), None, false);

        assert_eq!(code, "");
        assert_eq!(text, "APP_KEY=old\nAPP_KEY=base64:K+/=\n");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_keeps_its_permissions_and_its_link() {
        use std::os::unix::fs::PermissionsExt;

        let folder = folder("permissions");
        let real = folder.join(".env.shared");
        let link = folder.join(".env");

        std::fs::write(&real, "APP_KEY=\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        write_key(&link, &folder.join(".env.example"), "base64:K+/=", false).unwrap();

        let mode = std::fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        let leftovers = std::fs::read_dir(&folder).unwrap().count();

        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "APP_KEY=base64:K+/=\n"
        );
        assert_eq!((mode, leftovers), (0o600, 2));

        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_value_is_set_when_it_has_a_text() {
        assert!(is_set("base64:abc="));
        assert!(is_set("\"base64:abc=\" # the key"));
        assert!(is_set("'abc'"));
        assert!(!is_set(""));
        assert!(!is_set("   \n"));
        assert!(!is_set("\"\""));
        assert!(!is_set("# no key yet"));
    }
}
