# Paths and Files

> **TL;DR** `Path` finds the folders of your project, `File` reads and writes one file,
> and `Folder` reads a folder with everything inside it. Creating one touches nothing:
> `load()` reads it from the disk.

- [Introduction](#introduction)
- [Paths of the Project](#paths-of-the-project)
    - [Available Folders](#available-folders)
    - [Changing a Folder](#changing-a-folder)
    - [Other Paths](#other-paths)
- [Files](#files)
    - [Loading a File](#loading-a-file)
    - [The Fields of a File](#the-fields-of-a-file)
    - [Reading a File](#reading-a-file)
    - [Writing a File](#writing-a-file)
    - [Copying and Moving Files](#copying-and-moving-files)
    - [Removing Files](#removing-files)
    - [Reading and Writing in Parts](#reading-and-writing-in-parts)
    - [Saving Uploads](#saving-uploads)
    - [Checking a File](#checking-a-file)
- [Folders](#folders)
    - [Loading a Folder](#loading-a-folder)
    - [The Fields of a Folder](#the-fields-of-a-folder)
    - [Finding Files by a Pattern](#finding-files-by-a-pattern)
    - [Copying and Moving Folders](#copying-and-moving-folders)
    - [Removing Folders](#removing-folders)
    - [Checking a Folder](#checking-a-folder)
- [Code That Is Not Async](#code-that-is-not-async)

## Introduction

Your application reads and writes files: views, logs, reports, the uploads of your users.
Athenna gives you three helpers for them. `Path` finds the folders of your project, `File`
reads and writes one file, and `Folder` reads a folder and finds its files.

Each folder of the project has a method on `Path`, so you never write the same path twice:

```rust
use athenna::prelude::*;

let view = Path::views("users/index.html");

assert_eq!(view, Path::pwd("resources/views/users/index.html"));
```

## Paths of the Project

Each folder of the [table below](#available-folders) has a method that receives a path
inside it, and returns a `PathBuf`. Use `""` for the folder itself. The folders start in the folder where the program runs.

The paths are cleaned without touching the disk. `a/../b` is `b`, and a `/` at the start
is ignored, so the path stays inside the folder:

```rust
# use athenna::prelude::*;
assert_eq!(Path::storage("logs/../app.log"), Path::pwd("src/storage/app.log"));
assert_eq!(Path::storage("/app.log"), Path::pwd("src/storage/app.log"));
assert_eq!(Path::logs(""), Path::pwd("src/storage/logs"));
```

> [!WARNING]
> Never build a path with a text that came from a user. A `..` in the middle of it can
> still leave the folder. For an upload, use [`mocked_values()`](#saving-uploads).

### Available Folders

| Method | Folder | Key in JSON |
| --- | --- | --- |
| `Path::bin()` | `bin` | `bin` |
| `Path::src()` | `src` | `src` |
| `Path::app()` | `app` | `app` |
| `Path::bootstrap()` | `bootstrap` | `bootstrap` |
| `Path::config()` | `src/config` | `config` |
| `Path::database()` | `src/database` | `database` |
| `Path::lang()` | `src/lang` | `lang` |
| `Path::events()` | `src/events` | `events` |
| `Path::listeners()` | `src/events/listeners` | `listeners` |
| `Path::providers()` | `src/providers` | `providers` |
| `Path::facades()` | `src/facades` | `facades` |
| `Path::public()` | `public` | `public` |
| `Path::resources()` | `resources` | `resources` |
| `Path::api_resources()` | `src/resources` | `api_resources` |
| `Path::routes()` | `src/routes` | `routes` |
| `Path::storage()` | `src/storage` | `storage` |
| `Path::tests()` | `tests` | `tests` |
| `Path::logs()` | `src/storage/logs` | `logs` |
| `Path::views()` | `resources/views` | `views` |
| `Path::static_files()` | `public/static` | `static` |
| `Path::assets()` | `public/assets` | `assets` |
| `Path::locales()` | `resources/locales` | `locales` |
| `Path::stubs()` | `tests/stubs` | `stubs` |
| `Path::fixtures()` | `tests/fixtures` | `fixtures` |
| `Path::mcp()` | `src/mcp` | `mcp` |
| `Path::http()` | `src/http` | `http` |
| `Path::guards()` | `src/http/guards` | `guards` |
| `Path::console()` | `src/console` | `console` |
| `Path::models()` | `src/models` | `models` |
| `Path::services()` | `src/services` | `services` |
| `Path::jobs()` | `src/jobs` | `jobs` |
| `Path::workers()` | `src/workers` | `workers` |
| `Path::repositories()` | `src/repositories` | `repositories` |
| `Path::commands()` | `src/console/commands` | `commands` |
| `Path::controllers()` | `src/http/controllers` | `controllers` |
| `Path::tools()` | `src/mcp/tools` | `tools` |
| `Path::exceptions()` | `src/exceptions` | `exceptions` |
| `Path::middlewares()` | `src/http/middlewares` | `middlewares` |
| `Path::interceptors()` | `src/http/interceptors` | `interceptors` |
| `Path::terminators()` | `src/http/terminators` | `terminators` |
| `Path::validators()` | `src/validators` | `validators` |
| `Path::cron()` | `src/cron` | `cron` |
| `Path::schedulers()` | `src/cron/schedulers` | `schedulers` |
| `Path::migrations()` | `src/database/migrations` | `migrations` |
| `Path::seeders()` | `src/database/seeders` | `seeders` |

### Changing a Folder

Each folder has a `set_` method, such as `Path::set_views()`. The change is for the whole
program. A relative folder starts where the program runs, and an absolute one is used as
it is:

```rust
# use athenna::prelude::*;
Path::set_views("templates");

assert_eq!(Path::views("home.html"), Path::pwd("templates/home.html"));
assert_eq!(Path::dirs().views, "templates");
```

`Path::dirs()` returns a copy of every folder as a `PathDirs`. You may change some folders
at once with `Path::merge_dirs()`. Call it when the application starts, because two calls
at the same time may lose one of the changes:

```rust
# use athenna::prelude::*;
Path::merge_dirs(|dirs| {
    dirs.public = "web".to_string();
    dirs.static_files = "web/files".to_string();
});

assert_eq!(Path::static_files("app.css"), Path::pwd("web/files/app.css"));
```

A `PathDirs` reads the keys of the [table above](#available-folders) from JSON, as
`directories` did in `.athennarc.json`. A missing key keeps its default:

```rust
# use athenna::prelude::*;
let dirs = Json::parse::<PathDirs>(r#"{ "views": "templates", "api_resources": "src/api" }"#)
    .unwrap_or_default();

assert_eq!(dirs.views, "templates");
assert_eq!(dirs.api_resources, "src/api");
assert_eq!(dirs.storage, PathDirs::default().storage);
```

### Other Paths

These paths are not folders of the project:

| Method | Result |
| --- | --- |
| `Path::pwd(sub)` | `sub` inside the folder where the program runs |
| `Path::vm_tmp(sub)` | `sub` inside the temporary folder of the system |
| `Path::vm_home(sub)` | `sub` inside the home of the user, or the temporary folder when there is none |
| `Path::remove_ext(path)` | The path without the extension of its file |

They clean the path in the same way as the folders of the project:

```rust
# use athenna::prelude::*;
use std::path::PathBuf;

assert_eq!(Path::vm_tmp("report.csv"), std::env::temp_dir().join("report.csv"));
assert_eq!(Path::remove_ext("src/models/user.rs"), PathBuf::from("src/models/user"));
```

## Files

### Loading a File

Creating a `File` touches nothing, so `File::new()` never fails. `load()` reads the file
from the disk, with its dates, its size and its content. A relative path starts where the
program runs.

`File::with_content()` gives the file a content. When the file does not exist yet,
`load()` creates it, with its folders:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let file = File::with_content(Path::storage("reports/day.txt"), "sales: 10")
    .load()
    .await?;

assert!(file.file_exists);
assert_eq!(file.base, "day.txt");
assert_eq!(file.file_size.as_deref(), Some("9B"));
assert_eq!(file.get_content_as_string().await?, "sales: 10");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

When the file already exists, `load()` reads what is on the disk, and the content you gave
is not written. When the file does not exist and has no content, `load()` returns an error.

`load()` keeps the content in memory. For a big file, such as a video, you may skip it with
`without_content()`, written after `load()`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
# File::create_file_of_size(Path::storage("video.mp4"), 1024).await?;
let video = File::new(Path::storage("video.mp4")).load().without_content().await?;

assert_eq!(video.content, None);
assert!(File::new(Path::storage("missing.txt")).load().await.is_err());
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### The Fields of a File

A `File` has these fields. The dates and the size are filled by `load()`:

| Field | What it has |
| --- | --- |
| `dir` | The folder of the file |
| `name` | The name without the extension, such as `day` |
| `base` | The name with the extension, such as `day.txt` |
| `path` | The whole path |
| `href` | The path as a `file://` address |
| `extension` | The extension with its dot, such as `.txt`, or empty |
| `mime` | The MIME type by the extension, such as `text/plain`, when it is known |
| `created_at` | When it was created, as an `Option<SystemTime>`. Some systems do not tell it |
| `accessed_at` | When it was last read |
| `modified_at` | When it was last changed |
| `file_size` | The size, such as `1.5KB` |
| `file_exists` | Whether the file exists |
| `is_copy` | Whether it was made by `copy()` |
| `content` | The content, as `Option<Vec<u8>>`, when it was read or given |
| `original_dir`, `original_name`, `original_base`, `original_path`, `original_href` | The parts it was created with, before `mocked_values()` |
| `original_file_exists` | Whether the original path existed when it was created |

`to_json()` writes the fields as JSON, with the keys in snake case and the dates as ISO
texts in UTC, such as `2024-05-01T12:30:00.000Z`. The content is left out, because it can
be big:

```rust
# use athenna::prelude::*;
let file = File::new("/app/storage/day.txt");

assert_eq!(file.name, "day");
assert_eq!(file.mime.as_deref(), Some("text/plain"));
assert_eq!(file.to_json()["file_exists"], false);
```

### Reading a File

These methods return the content. It comes from memory when the file was loaded with it,
and from the disk otherwise:

| Method | Result |
| --- | --- |
| `get_content()` | The bytes, as `Vec<u8>` |
| `get_content_as_string()` | A `String`. It fails when the content is not UTF-8 |
| `get_content_as_json::<T>()` | The JSON read into any type, such as a `Value` or your own struct |
| `get_content_as_yaml::<T>()` | The YAML read into any type. It needs the `yaml` feature |
| `get_content_as_builder()` | The JSON in an [`ObjectBuilder`](json.md) |

For example, you may read a JSON file into a `Value`, or into an `ObjectBuilder`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let json = r#"{ "name": "Ana", "address": { "city": "Lima" } }"#;
let file = File::with_content(Path::storage("user.json"), json).load().await?;

let user: Value = file.get_content_as_json().await?;
let builder = file.get_content_as_builder().await?;

assert_eq!(user["name"], "Ana");
assert_eq!(builder.get("address.city"), Some(&json!("Lima")));
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

To read YAML, turn on the `yaml` feature of `athenna`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let file = File::with_content(Path::storage("compose.yml"), "version: 3").load().await?;
let compose: Value = file.get_content_as_yaml().await?;

assert_eq!(compose, json!({ "version": 3 }));
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Writing a File

| Method | What it does |
| --- | --- |
| `set_content(data)` | Replaces the whole content. It creates the file and its folders when needed |
| `append(data)` | Adds data at the end. The file must exist |
| `prepend(data)` | Adds data at the start. The file must exist |

When the file was loaded with its content, the content in memory changes too:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let mut log = File::with_content(Path::storage("app.log"), "started\n").load().await?;

log.append("ready\n").await?;
log.prepend("# app.log\n").await?;

assert_eq!(log.get_content_as_string().await?, "# app.log\nstarted\nready\n");

log.set_content("cleared\n").await?;

assert_eq!(log.get_content_as_string().await?, "cleared\n");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Copying and Moving Files

`copy()` and `move_to()` create the folders of the new path, and replace a file that is
already there. Both return the `File` of the new path, loaded without its content, so a big
file never goes to memory. `copy()` refuses to copy a file onto itself:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let file = File::with_content(Path::storage("avatar.png"), "...").load().await?;

let copy = file.copy(Path::storage("backup/avatar.png")).await?;
let moved = copy.move_to(Path::storage("avatars/ana.png")).await?;

assert!(File::exists(Path::storage("avatar.png")).await);
assert!(!File::exists(Path::storage("backup/avatar.png")).await);
assert_eq!(moved.base, "ana.png");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

The method is `move_to()`, because `move` is a word that Rust keeps for itself.

### Removing Files

`remove()` removes the file, and fails when it does not exist. `File::safe_remove()`
receives a path, and a file that does not exist is not an error:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let mut file = File::with_content(Path::storage("old.txt"), "...").load().await?;

file.remove().await?;

assert!(!file.file_exists);
assert!(file.remove().await.is_err());

File::safe_remove(Path::storage("old.txt")).await?;
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Reading and Writing in Parts

A stream reads or writes a file in parts, without the whole content in memory.
`create_read_stream()` opens the file to read it. `create_write_stream()` creates the file
and its folders, and replaces what it had. The prelude brings the methods of the streams,
such as `write_all()` and `read_to_string()`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let export = File::new(Path::storage("export.csv"));
let mut writer = export.create_write_stream().await?;

writer.write_all(b"id,name\n").await?;
writer.write_all(b"1,Ana\n").await?;
writer.flush().await?;

let mut reader = export.create_read_stream().await?;
let mut text = String::new();

reader.read_to_string(&mut text).await?;

assert_eq!(text, "id,name\n1,Ana\n");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Saving Uploads

Never trust the name of a file sent by a user. `mocked_values()` gives the file a random
name with the same extension, when it does not exist yet. The name it was created with
stays in `original_name`:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let upload = File::with_content(Path::storage("uploads/photo.png"), "...").mocked_values();

assert_ne!(upload.name, "photo");
assert_eq!(upload.extension, ".png");
assert_eq!(upload.original_name, "photo");

let upload = upload.load().await?;

assert!(upload.file_exists);
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

To test the limits of your uploads, `File::create_file_of_size()` creates a file with an
amount of bytes, and its folders:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::create_file_of_size(Path::storage("big.bin"), 2048).await?;

let file = File::new(Path::storage("big.bin")).load().await?;

assert_eq!(file.file_size.as_deref(), Some("2KB"));
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Checking a File

| Method | Result |
| --- | --- |
| `File::exists(path)` | Whether a file exists in the path. A folder is not a file |
| `File::is_file(path)` | Whether the path is a file. It fails when nothing exists in the path |

A folder is not a file, so `File::exists()` is `false` for a folder:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::with_content(Path::storage("notes.txt"), "...").load().await?;

assert!(File::exists(Path::storage("notes.txt")).await);
assert!(!File::exists(Path::storage("")).await);
assert!(!File::is_file(Path::storage("")).await?);
assert!(File::is_file(Path::storage("missing.txt")).await.is_err());
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

## Folders

### Loading a Folder

A `Folder` works as a `File`. Creating it touches nothing, and `load()` reads it from the
disk, with its files and its folders, and theirs. When the folder does not exist, `load()`
creates it with the folders before it. The files and the folders are sorted by name:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::with_content(Path::storage("reports/all.csv"), "id\n").load().await?;
File::with_content(Path::storage("reports/2026/jan.csv"), "id\n").load().await?;

let reports = Folder::new(Path::storage("reports")).load().await?;

assert_eq!(reports.files[0].base, "all.csv");
assert_eq!(reports.folders[0].name, "2026");
assert_eq!(reports.folders[0].files[0].base, "jan.csv");
assert_eq!(reports.folder_size.as_deref(), Some("6B"));
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

`load()` reads the folders inside it, and theirs, but not the content of the files. You may
change what it reads with these methods, written after `load()`:

| Method | Means |
| --- | --- |
| `without_sub()` | Read only the files of the folder itself |
| `with_content()` | Read the content of each file into memory |

For example, to read only the files of the folder itself, with their content:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
# File::with_content(Path::storage("reports/all.csv"), "id\n").load().await?;
# File::with_content(Path::storage("reports/2026/jan.csv"), "id\n").load().await?;
let reports = Folder::new(Path::storage("reports")).load().without_sub().with_content().await?;

assert!(reports.folders.is_empty());
assert_eq!(reports.files[0].content.as_deref(), Some("id\n".as_bytes()));
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### The Fields of a Folder

| Field | What it has |
| --- | --- |
| `dir` | The folder that has this one |
| `name`, `base` | The name of the folder. `base` is the same |
| `path` | The whole path |
| `files` | The `File` of each file inside it, after it is loaded |
| `folders` | The `Folder` of each folder inside it, after it is loaded with `with_sub` |
| `created_at`, `accessed_at`, `modified_at` | Its dates, after it is loaded |
| `folder_size` | The size of the files it read, such as `1.5MB` |
| `folder_exists` | Whether the folder exists |
| `is_copy` | Whether it was made by `copy()` |
| `original_dir`, `original_name`, `original_base`, `original_path` | The parts it was created with, before `mocked_values()` |
| `original_folder_exists` | Whether the original path existed when it was created |

`mocked_values()` gives a folder that does not exist yet a random name, and `to_json()`
writes it as JSON, with the keys in snake case:

```rust
# use athenna::prelude::*;
let folder = Folder::new("/app/storage/new").mocked_values();

assert_ne!(folder.name, "new");
assert_eq!(folder.original_name, "new");
assert_eq!(folder.to_json()["original_name"], "new");
```

### Finding Files by a Pattern

`get_files_by_pattern()` returns the files inside the folder, and inside its folders, whose
path from the folder matches a pattern, such as `**/*.rs`, `models/*.rs` or
`**/*.{yml,yaml}`. A `*` never crosses a `/`, and `**/*` matches every file.
`get_folders_by_pattern()` does the same for the folders, and `**` matches all of them:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::with_content(Path::storage("reports/all.csv"), "id\n").load().await?;
File::with_content(Path::storage("reports/2026/jan.csv"), "id\n").load().await?;
File::with_content(Path::storage("reports/2026/notes.txt"), "...").load().await?;

let reports = Folder::new(Path::storage("reports"));

assert_eq!(reports.get_files_by_pattern("*.csv").await?.len(), 1);
assert_eq!(reports.get_files_by_pattern("**/*.csv").await?.len(), 2);
assert_eq!(reports.get_folders_by_pattern("**").await?[0].name, "2026");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

These methods read the disk again, so they find the files created after `load()`. They
create the folder when it does not exist, as `load()` does. A pattern that is not valid,
such as `**/[.rs`, is an error.

### Copying and Moving Folders

`copy()` and `move_to()` take the folder and all it has to another path, and create the
folders before it. Both return the `Folder` of the new path, loaded. A folder cannot go
inside itself:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::with_content(Path::storage("reports/all.csv"), "id\n").load().await?;

let reports = Folder::new(Path::storage("reports"));
let copy = reports.copy(Path::storage("backup/reports")).await?;

assert!(copy.is_copy);
assert_eq!(copy.files[0].base, "all.csv");
assert!(reports.copy(Path::storage("reports/inside")).await.is_err());

let moved = copy.move_to(Path::storage("archive")).await?;

assert!(!Folder::exists(Path::storage("backup/reports")).await);
assert_eq!(moved.files.len(), 1);
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

`move_to()` also fails when a folder with files is already in the new path.

### Removing Folders

`remove()` removes the folder and all it has, and fails when it does not exist.
`Folder::safe_remove()` receives a path, and a folder that does not exist is not an error:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let mut cache = Folder::new(Path::storage("cache")).load().await?;

cache.remove().await?;

assert!(!cache.folder_exists);
assert!(cache.remove().await.is_err());

Folder::safe_remove(Path::storage("cache")).await?;
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

### Checking a Folder

| Method | Result |
| --- | --- |
| `Folder::exists(path)` | Whether a folder exists in the path. A file is not a folder |
| `Folder::is_folder(path)` | Whether the path is a folder. It fails when nothing exists in the path |
| `Folder::folder_size(path)` | The bytes of all the files inside it, and inside its folders, as a `u64`. Links are not counted |

`Parser::size_to_byte()` writes the bytes of `folder_size()` as a size for a person:

```rust
# use athenna::prelude::*;
# #[tokio::main(flavor = "current_thread")]
# async fn main() -> Result<()> {
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
File::create_file_of_size(Path::storage("videos/intro.mp4"), 1536).await?;

assert!(Folder::exists(Path::storage("videos")).await);
assert!(Folder::is_folder(Path::storage("videos")).await?);
assert_eq!(Folder::folder_size(Path::storage("videos")).await?, 1536);
assert_eq!(Parser::size_to_byte(1536), "1.5KB");
# Folder::safe_remove(Path::storage("")).await?;
# Ok(())
# }
```

## Code That Is Not Async

The methods that touch the disk are `async`. For code that is not async, most of them have
a `_sync` twin, which blocks the thread until it ends:

```rust
# use athenna::prelude::*;
# Path::set_storage(Path::vm_tmp(format!("athenna-{}", Str::random(12))).display().to_string());
let file = File::with_content(Path::storage("hello.txt"), "Hello!").load_sync()?;

assert_eq!(file.get_content_as_string_sync()?, "Hello!");
assert!(Folder::exists_sync(Path::storage("")));
# Folder::safe_remove_sync(Path::storage(""))?;
# Ok::<(), Exception>(())
```

| Method | Twin that is not async |
| --- | --- |
| `File::exists(path)` | `File::exists_sync(path)` |
| `File::is_file(path)` | `File::is_file_sync(path)` |
| `file.load()` | `file.load_sync()` |
| `file.load_with(options)` | `file.load_with_sync(options)` |
| `file.copy(path)` | `file.copy_sync(path)` |
| `file.move_to(path)` | `file.move_to_sync(path)` |
| `file.remove()` | `file.remove_sync()` |
| `file.set_content(data)` | `file.set_content_sync(data)` |
| `file.append(data)` | `file.append_sync(data)` |
| `file.prepend(data)` | `file.prepend_sync(data)` |
| `file.get_content()` | `file.get_content_sync()` |
| `file.get_content_as_string()` | `file.get_content_as_string_sync()` |
| `file.get_content_as_json::<T>()` | `file.get_content_as_json_sync::<T>()` |
| `file.get_content_as_yaml::<T>()` | `file.get_content_as_yaml_sync::<T>()` |
| `file.get_content_as_builder()` | `file.get_content_as_builder_sync()` |
| `Folder::exists(path)` | `Folder::exists_sync(path)` |
| `Folder::is_folder(path)` | `Folder::is_folder_sync(path)` |
| `Folder::folder_size(path)` | `Folder::folder_size_sync(path)` |
| `Folder::safe_remove(path)` | `Folder::safe_remove_sync(path)` |
| `folder.load()` | `folder.load_sync()` |
| `folder.load_with(options)` | `folder.load_with_sync(options)` |
| `folder.copy(path)` | `folder.copy_sync(path)` |
| `folder.move_to(path)` | `folder.move_to_sync(path)` |
| `folder.remove()` | `folder.remove_sync()` |
| `folder.get_files_by_pattern(pattern)` | `folder.get_files_by_pattern_sync(pattern)` |
| `folder.get_folders_by_pattern(pattern)` | `folder.get_folders_by_pattern_sync(pattern)` |

`File::safe_remove()`, `File::create_file_of_size()` and the streams have no `_sync` twin.
