# File Storage

> **TL;DR** Read and write files with `Storage`, on a local folder, Amazon S3, R2 or
> MinIO. The code is the same on all of them: you choose the disk in the configuration,
> and a test uses the driver `fake`.

- [Introduction](#introduction)
- [Configuration](#configuration)
    - [Available Drivers](#available-drivers)
    - [S3 Compatible Services](#s3-compatible-services)
- [Obtaining Disk Instances](#obtaining-disk-instances)
    - [Disks With Other Options](#disks-with-other-options)
- [Retrieving Files](#retrieving-files)
    - [Reading Part of a File](#reading-part-of-a-file)
    - [File URLs](#file-urls)
    - [Signed URLs](#signed-urls)
    - [Serving Files Over HTTP](#serving-files-over-http)
    - [File Metadata](#file-metadata)
- [Storing Files](#storing-files)
    - [Streaming Large Files](#streaming-large-files)
    - [Storing Files From a URL](#storing-files-from-a-url)
    - [Copying and Moving Files](#copying-and-moving-files)
- [Deleting Files](#deleting-files)
- [Listing Files](#listing-files)
- [Keys](#keys)
- [Custom Drivers](#custom-drivers)
- [Testing](#testing)

## Introduction

Applications keep many kinds of files: the photos of the users, the invoices they download,
the videos they upload. Athenna gives you one API for all of them, whether they live in a
folder of the server, in Amazon S3 or in a service that speaks the API of S3, as Cloudflare
R2 and MinIO. Your code reads and writes the files in the same way on each of them.

```rust
use athenna::prelude::*;

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/intro.txt", "Hello Ana").await?;

assert_eq!(disk.get("guide/intro.txt").await?, "Hello Ana");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Configuration

The files live on disks. Each disk has a name and a driver, which decides where its files
are. The disks live in the `storage` section, `StorageConfig`, and `STORAGE_DISK` chooses
the default disk, `fs` when it is not set. Without a configuration, Athenna has two disks:

| Disk | Where the files are |
| --- | --- |
| `fs` | The folder `src/storage`, from `Path::storage("")` |
| `fake` | The memory of the program, for the tests |

Return the section from a `#[config]` function to create your own disks. Each disk starts
with its driver, and its options come after it:

```rust standalone_crate
use athenna::prelude::*;

#[config]
fn storage() -> StorageConfig {
    StorageConfig {
        disks: StorageConfig::disks([
            ("fs", DiskConfig::fs(Path::storage(""))),
            ("public", DiskConfig::fs(Path::storage("public")).url("https://example.com/files".into())),
            ("fake", DiskConfig::fake()),
            (
                "s3",
                DiskConfig::s3(env("AWS_S3_BUCKET_NAME", ""))
                    .region(env("AWS_REGION", ""))
                    .url(env("AWS_S3_PUBLIC_URL", ""))
                    .credentials(env("AWS_ACCESS_KEY_ID", ""), env("AWS_SECRET_ACCESS_KEY", "")),
            ),
        ]),
        ..StorageConfig::default()
    }
}

assert_eq!(Config::get::<StorageConfig>().disks["s3"].driver, "s3");
```

The options are `String`s, so `env()` reads them from the `.env` file, and a text written in
the code needs `.into()`, as the `url` of the disk `public`. A variable missing from `.env`
leaves its option out.

### Available Drivers

| Driver | Where the files are |
| --- | --- |
| `fs` | A folder of the server, the `root` of the disk |
| `s3` | A bucket of S3, with the feature `s3` |
| `fake` | The memory of the program, with the files of each disk apart |

| Option | What it does |
| --- | --- |
| `DiskConfig::fs(root)` | A disk `fs` in a folder |
| `DiskConfig::s3(bucket)` | A disk `s3` in a bucket |
| `DiskConfig::fake()` | A disk `fake` |
| `.url(env("CDN_URL", ""))` | The public address of the files, which `url()` joins with the key |
| `.region(env("AWS_REGION", ""))` | The region of S3, from `AWS_REGION` when it has none |
| `.credentials(key, secret)` | The access key of S3. Without it, the ones of the machine |
| `.endpoint(env("AWS_ENDPOINT", ""))` | The address of a service that speaks the API of S3 |
| `.path_style()` | Puts the bucket in the path of the address, as MinIO needs |
| `.mount("/documents")` | Serves the files of a disk `fs` [over HTTP](#serving-files-over-http), under a path |
| `.public()` | Lets anybody read the files of a mounted disk, without a signed URL |
| `.fail("bucket down")` | Makes every action of a `fake` disk fail, for the tests |
| `.option(name, value)` | An option of a [custom driver](#custom-drivers) |

The driver `s3` lives behind the feature `s3`, so turn it on in your `Cargo.toml`:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["storage", "s3"] }
```

Without `.credentials()`, or with empty ones, the driver uses the credentials of the machine:
the variables `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`, from the
process or from your `.env` file, then the role of the server in EKS, ECS or EC2. The
credentials are kept as a `Secret`, so they never show up in a log or in an error.

When the application starts, `StorageProvider` builds the driver of each disk, so a
`STORAGE_DISK` that is not a disk, a driver that does not exist or a disk `s3` without its
bucket stops it with a `StorageError`. It never reaches S3.

### S3 Compatible Services

The driver `s3` works with any service that speaks the API of S3, as Cloudflare R2,
DigitalOcean Spaces and MinIO. Give it the address of the service with `.endpoint()`, and
call `.path_style()` for the services that need the bucket in the path, as MinIO:

```rust
# use athenna::prelude::*;
let minio = DiskConfig::s3("photos".into())
    .endpoint("http://localhost:9000".into())
    .path_style()
    .credentials("minioadmin".into(), "minioadmin".into());
```

## Obtaining Disk Instances

`Storage::disk()` gives a disk by its name. The functions of `Storage` itself, such as
`Storage::put()`, use the default disk:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Storage::put("reports/monthly.csv", "name,total\nAna,42\n").await?;

Storage::disk("s3")?
    .put("reports/monthly.csv", "name,total\nAna,42\n")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`Storage::disk()` fails with `StorageError::NotConfigured` when the disk is not in the
configuration, so it needs a `?`. A disk builds its driver once, and builds it again only
when its configuration changes, so asking for it on each request costs almost nothing.
Cloning a `Disk` is cheap, too.

### Disks With Other Options

`with_options()` gives the same disk with other options, as another bucket. The disk of the
configuration does not change:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let videos = Storage::disk("s3")?.with_options(|config| config.bucket("videos".into()))?;

videos.put("intro.mp4", vec![0; 16]).await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

## Retrieving Files

`get()` reads a file as text, and `get_buffer()` reads its bytes. `exists()` tells if it
exists:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/retrieve.csv", "name,total").await?;

let text = disk.get("guide/retrieve.csv").await?;
let bytes = disk.get_buffer("guide/retrieve.csv").await?;

assert!(disk.exists("guide/retrieve.csv").await?);
assert_eq!(text.len(), bytes.len());
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Reading a file that does not exist fails with `StorageError::NotFound`, whose status is
`404`, so a handler that returns it answers `404` without more code. Its message has the key,
never the folder of the server or the bucket.

`get()` and `get_buffer()` keep the whole file in memory. For a big file, `get_stream()` gives
its bytes as they arrive, and you read it as the stream of a file:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let mut video = Storage::disk("s3")?.get_stream("videos/intro.mp4").await?;
let mut file = File::new(Path::storage("intro.mp4")).create_write_stream().await?;
let mut chunk = vec![0; 64 * 1024];

loop {
    let read = video.read(&mut chunk).await?;

    if read == 0 {
        break;
    }

    file.write_all(&chunk[..read]).await?;
}

file.flush().await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### Reading Part of a File

`range()` reads only a part of the file, with a range of Rust: `0..=1023` reads the first
KiB, and `1024..` goes to the end. A range that starts after the end of the file gives no
bytes:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/range.txt", "hello world").await?;

assert_eq!(disk.get_buffer("guide/range.txt").range(0..=4).await?, b"hello");
assert_eq!(disk.get_buffer("guide/range.txt").range(6..).await?, b"world");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

### File URLs

`url()` gives the public URL of a file: the `url` of the disk with the key. Without `url`, a
disk `s3` uses the address of its bucket, a [public mounted](#serving-files-over-http) disk
`fs` uses your `APP_URL` with its mount, and another disk `fs` fails with
`StorageError::NotSupported`. `parse_url()` reads the key back from a URL, and gives `None`
for a URL of another place:

```rust
# use athenna::prelude::*;
let disk = Storage::disk("fake")?.with_options(|config| config.url("https://cdn.example.com".into()))?;
let url = disk.url("avatars/1 a.png")?;

assert_eq!(url, "https://cdn.example.com/avatars/1%20a.png");
assert_eq!(disk.parse_url(&url).as_deref(), Some("avatars/1 a.png"));
assert_eq!(disk.parse_url("https://example.com/a.png"), None);
# Ok::<(), Exception>(())
```

A public URL does not make the file public: the policy of the bucket decides who reads it.

### Signed URLs

`get_signed_url()` gives a URL that lets its holder read a file for 5 minutes, without
credentials, as for a private invoice. Its options come after it:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let invoice = Storage::disk("s3")?
    .get_signed_url("invoices/1.pdf")
    .content_disposition(r#"attachment; filename="invoice.pdf""#)
    .expires_in(Duration::from_secs(600))
    .await?;

println!("{}, until {}", invoice.url, invoice.expires_at);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

With `SignedUrlMethod::Put`, the URL lets the browser upload the file straight to the bucket,
so a big video never passes through your server. `content_type()` makes the upload send that
`Content-Type`:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let upload = Storage::disk("s3")?
    .get_signed_url("uploads/intro.mp4")
    .method(SignedUrlMethod::Put)
    .content_type("video/mp4")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Option | What it does |
| --- | --- |
| `.method(SignedUrlMethod::Put)` | Lets the holder write the file, not read it |
| `.expires_in(Duration::from_secs(600))` | How long the URL works: 5 minutes by default, and at most 7 days |
| `.content_type("video/mp4")` | For `Put`: the `Content-Type` that the upload must send |
| `.content_disposition("attachment")` | For `Get`: makes the browser download the file |
| `.response_content_type("application/pdf")` | For `Get`: the `Content-Type` of the answer |

A client may send any bytes with the `Content-Type` you signed, so check the file before you
use it. Only `s3`, `fake` and a [mounted](#serving-files-over-http) disk `fs` sign URLs, and
`fs` signs only `Get`.

### Serving Files Over HTTP

A disk `fs` may be served by your application, with the feature `http`, under a path of its
own. Give it a `mount`:

```rust standalone_crate
# use athenna::prelude::*;
#[config]
fn storage() -> StorageConfig {
    StorageConfig {
        disks: StorageConfig::disks([
            ("documents", DiskConfig::fs(Path::storage("documents")).mount("/documents")),
            ("avatars", DiskConfig::fs(Path::storage("avatars")).mount("/avatars").public()),
        ]),
        ..StorageConfig::default()
    }
}
#
# assert_eq!(Config::get::<StorageConfig>().disks["avatars"].mount.as_deref(), Some("/avatars"));
```

A file of a mounted disk opens only with a URL of `get_signed_url()`, signed with your
`APP_KEY`, as a private invoice. With `.public()`, anybody reads its files, and `url()` gives
their address, as for the avatars of your users. A route, and a file of the folder `public`,
come before a mount.

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let invoice = Storage::disk("documents")?
    .get_signed_url("invoices/1.pdf")
    .content_disposition(r#"attachment; filename="invoice.pdf""#)
    .await?;

// As https://example.com/documents/invoices/1.pdf?response-content-disposition=..&expires=..&signature=..
println!("{}", invoice.url);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A link that changed, or that expired, receives a 403. A page, as HTML or XML, is downloaded
instead of shown, unless the link asks for its type, and every file has a
`Content-Security-Policy` that runs no script, so a file that a user uploaded never runs as
a page of your site. Only `GET` and `HEAD` reach a mount.

### File Metadata

`stat()` gives the size, the type, the date and the metadata of a file:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/stat.json", "{}").metadata("owner", "7").await?;

let stat = disk.stat("guide/stat.json").await?;

assert_eq!(stat.size, 2);
assert_eq!(stat.content_type.as_deref(), Some("application/json"));
assert_eq!(stat.metadata["owner"], "7");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The type comes from the extension of the key, or from the one given when the file was
written. It is never read from the bytes, so never use it to check a file that a user sent.

## Storing Files

`put()` writes a file, replacing the one with the same key. It receives a text or bytes. The
options of how the file is written come after it:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Storage::disk("s3")?
    .put("invoices/1.pdf", vec![0x25, 0x50, 0x44, 0x46])
    .content_type("application/pdf")
    .cache_control("max-age=31536000")
    .metadata("owner", "7")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

| Option | What it does |
| --- | --- |
| `.content_type("image/png")` | The type. Without it, the type of the extension of the key, or `application/octet-stream` |
| `.content_disposition("attachment")` | The `Content-Disposition` that S3 answers |
| `.content_encoding("gzip")` | The `Content-Encoding` that S3 answers |
| `.cache_control("max-age=60")` | The `Cache-Control` that S3 answers |
| `.metadata("owner", "7")` | A metadata, which `stat()` reads back |
| `.acl(Acl::PublicRead)` | Who may read the file in S3 |

A disk `fs` keeps only the bytes. The file is written beside its place and renamed over it,
so a reader never sees half of a file, and a write that fails keeps the file that was there.

### Streaming Large Files

`put()` keeps the whole file in memory. `put_stream()` writes anything that reads bytes, as the
stream of a file or of `HttpClient`, as they arrive. In S3, the file goes in parts of 5 MiB, 4 at
a time, so an upload uses about 20 MiB of memory whatever its size. `on_progress()` tells
how many bytes were written:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let video = File::new(Path::storage("intro.mp4")).create_read_stream().await?;

Storage::disk("s3")?
    .put_stream("videos/intro.mp4", video)
    .on_progress(|progress| println!("{} bytes", progress.loaded))
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`part_size()` and `queue_size()` change the size of the parts and how many go at a time. When
the stream fails in the middle, the upload is cancelled in S3, so no part is left behind.

### Storing Files From a URL

`put_from_url()` downloads a URL into a file as a stream. Its type comes from the answer of
the URL, unless you give one:

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Storage::disk("s3")?
    .put_from_url("avatars/1.png", "https://example.com/photos/ana.png")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

> **Warning**
> Never give `put_from_url()` a URL that a user typed without checking it: your server would
> download anything its network reaches, as the internal addresses of the cloud.

### Copying and Moving Files

`copy()` and `move_to()` copy or move a file inside its disk, replacing the one at the
destination. `to_disk()` sends it to another disk, as a stream, with its type and its
metadata:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/copy.txt", "hello").await?;
disk.copy("guide/copy.txt", "guide/copy-2.txt").await?;
disk.move_to("guide/copy-2.txt", "guide/archive/copy.txt").await?;

assert!(disk.exists("guide/archive/copy.txt").await?);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

```rust no_run
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Storage::disk("fs")?
    .move_to("tmp/report.pdf", "reports/report.pdf")
    .to_disk("s3")
    .await?;
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A move to another disk deletes the file only after the copy is done.

## Deleting Files

`delete()` deletes a file. A file that does not exist is not an error. `delete_all()` deletes
the files of a folder, with the files of its folders:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

disk.put("guide/delete/1.png", "x").await?;
disk.put("guide/delete-me.png", "x").await?;

disk.delete("guide/delete-me.png").await?;
disk.delete_all("guide/delete").await?;

assert!(!disk.exists("guide/delete/1.png").await?);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A folder ends at a `/`: `delete_all("users/1")` deletes `users/1/avatar.png`, never
`users/10/avatar.png`. `delete_all("")` deletes every file of the disk.

## Listing Files

`list()` gives one page of the files of a folder, with the files of its folders, in the
order of their keys. A page has 1000 files, or the `limit()` you give, and its `next_cursor`
reads the next one:

```rust
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
let disk = Storage::disk("fake")?;

for key in ["guide/list/a.png", "guide/list/b.png", "guide/list/c/d.png"] {
    disk.put(key, "x").await?;
}

let mut page = disk.list("guide/list").limit(2).await?;
let mut keys: Vec<String> = page.files.iter().map(|file| file.key.clone()).collect();

while let Some(cursor) = page.next_cursor {
    page = disk.list("guide/list").limit(2).cursor(cursor).await?;
    keys.extend(page.files.iter().map(|file| file.key.clone()));
}

assert_eq!(keys, ["guide/list/a.png", "guide/list/b.png", "guide/list/c/d.png"]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

The cursor is the key of the last file of the page, so a file written while you read the
pages never makes another one repeat or go missing.

## Keys

A key is the path of a file inside its disk, as `users/1/avatar.png`. Every key is checked
before it reaches the driver, so no key reads or writes outside its disk:

- A `/` at the start or at the end, an empty part, as in `a//b`, and a `.` part are left out,
  so `/users/1.png` is `users/1.png`.
- A `..` part, a `\`, a control character and an empty key fail with
  `StorageError::InvalidKey`.
- In a disk `fs`, a symbolic link that leads outside the root fails too, and `list()` never
  follows a link.

Even so, never build a key with the name of a file that a user sent: another user could
choose the same name and replace their file.

## Custom Drivers

A driver is a type that implements `Driver`. `DriverFactory::create_driver()` gives it a
name, with the function that builds it for each disk, which receives the name of the disk and
its `DiskConfig`. A method that your driver does not need, as `get_signed_url()`, keeps its
default, which fails with `StorageError::NotSupported`:

```rust standalone_crate
use athenna::prelude::*;
use athenna::storage::{Driver, DriverFactory, FakeDriver, ListOptions, PutOptions, ReadRange};

/// Keeps the files in memory, with the URL of the option `host`.
struct MemoryDriver {
    files: FakeDriver,
    host: String,
}

impl Driver for MemoryDriver {
    async fn stat(&self, key: &str) -> Result<StatResult, StorageError> {
        self.files.stat(key).await
    }

    async fn get_stream(&self, key: &str, range: Option<ReadRange>) -> Result<FileStream, StorageError> {
        self.files.get_stream(key, range).await
    }

    async fn put(&self, key: &str, content: Vec<u8>, options: PutOptions) -> Result<(), StorageError> {
        self.files.put(key, content, options).await
    }

    async fn copy(&self, from: &str, to: &str) -> Result<(), StorageError> {
        self.files.copy(from, to).await
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.files.delete(key).await
    }

    async fn delete_all(&self, prefix: &str) -> Result<(), StorageError> {
        self.files.delete_all(prefix).await
    }

    async fn list(&self, prefix: &str, options: ListOptions) -> Result<ListResult, StorageError> {
        self.files.list(prefix, options).await
    }

    fn url(&self, key: &str) -> Result<String, StorageError> {
        Ok(format!("https://{}/{key}", self.host))
    }
}

# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
DriverFactory::create_driver("memory", |disk, config| {
    Ok(MemoryDriver {
        files: FakeDriver::new(disk, config)?,
        host: config.read_option("host").unwrap_or_default(),
    })
});

Config::set(
    "storage.disks.memory",
    DiskConfig::new("memory").option("host", "files.example.com"),
)?;

let disk = Storage::disk("memory")?;

disk.put("a.txt", "hello").await?;

assert_eq!(disk.get("a.txt").await?, "hello");
assert_eq!(disk.url("a.txt")?, "https://files.example.com/a.txt");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

`disk.driver::<S3Driver>()` gives the driver of a disk with its type, as the client of S3 of
`S3Driver::client()`, for what the driver does not do.

## Testing

A test makes a disk fake by pointing it to the driver `fake` with `Config::set()`. The code
under test keeps calling `Storage::disk("s3")`, and its files stay in memory:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Config::set("storage.disks.s3", DiskConfig::fake())?;

// The code under test...
Storage::disk("s3")?.put("avatars/1.png", vec![1, 2, 3]).await?;

let s3 = Storage::disk("s3")?;

assert!(s3.exists("avatars/1.png").await?);
assert_eq!(s3.get_buffer("avatars/1.png").await?, [1, 2, 3]);
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

Each fake disk has its own files, kept while the program runs, so they survive a new
`Config::set()`. `delete_all("")` clears them. [nextest](../../test/guide/testing.md) gives
each test its own process, so the files of a test never reach another one.

To check how your code handles a bucket that is down, `.fail()` makes every action of the
disk fail with your message. `url()` and `parse_url()` keep working, as in S3, where they
never reach the bucket:

```rust standalone_crate
# use athenna::prelude::*;
# tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
Config::set("storage.disks.s3", DiskConfig::fake().fail("bucket down"))?;

let error = Storage::disk("s3")?.put("avatars/1.png", vec![1]).await.unwrap_err();

assert_eq!(error.to_string(), "bucket down");
# Ok::<(), Exception>(())
# })?;
# Ok::<(), Exception>(())
```

A fake disk signs URLs too, with a predictable address, as
`https://fake.storage/get/avatars/1.png?expires=300`, so a test can compare them.
