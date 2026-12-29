use crate::StorageError;

/// The key of a file, checked before any driver sees it, so no driver, not even one of the
/// project, can read or write outside its disk.
///
/// A `/` at the start or the end, an empty part, as in `a//b`, and a `.` part are left
/// out, as Flysystem of Laravel does. A `..` part, a `\`, a control character and an empty
/// key fail with [`StorageError::InvalidKey`].
pub(crate) fn file(key: &str) -> Result<String, StorageError> {
    let clean = prefix(key)?;

    match clean.is_empty() {
        true => Err(invalid(key, "it is empty")),
        false => Ok(clean),
    }
}

/// A folder of the disk for `list()` and `delete_all()`, as [`file()`]. `""` is the whole
/// disk.
pub(crate) fn prefix(key: &str) -> Result<String, StorageError> {
    if key.chars().any(|character| character.is_control()) {
        return Err(invalid(key, "it has a control character"));
    }

    if key.contains('\\') {
        return Err(invalid(key, "it has `\\`"));
    }

    let mut parts = Vec::new();

    for part in key.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(invalid(key, "it has `..`")),
            part => parts.push(part),
        }
    }

    Ok(parts.join("/"))
}

/// The keys of a list are inside a folder: `users` lists `users/1.png`, never `users2.png`.
pub(crate) fn inside(key: &str, folder: &str) -> bool {
    folder.is_empty()
        || key
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn invalid(key: &str, reason: &'static str) -> StorageError {
    StorageError::InvalidKey {
        key: key
            .chars()
            .filter(|character| !character.is_control())
            .collect(),
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_cleaned() {
        assert_eq!(
            file("/users//1/./a.png/").ok().as_deref(),
            Some("users/1/a.png")
        );
        assert_eq!(file("a b+%#ç.png").ok().as_deref(), Some("a b+%#ç.png"));
        assert_eq!(prefix("/").ok().as_deref(), Some(""));
    }

    #[test]
    fn a_key_cannot_leave_the_disk() {
        for key in [
            "../a",
            "a/../../b",
            "..",
            "a\\b",
            "a\0b",
            "a\nb",
            "",
            "/",
            "./",
        ] {
            assert!(
                matches!(file(key), Err(StorageError::InvalidKey { .. })),
                "{key:?}"
            );
        }
    }

    #[test]
    fn a_folder_has_only_its_files() {
        assert!(inside("users/1.png", "users"));
        assert!(!inside("users2.png", "users"));
        assert!(!inside("users", "users"));
        assert!(inside("users", ""));
    }
}
