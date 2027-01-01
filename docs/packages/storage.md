# storage

> Read and write files on the local disk or on S3 with the same API.

- Crate: `athenna-storage`
- In Rust: object_store, with the feature `s3`, which uses the reqwest and the rustls of `common`
- Depends on: [common](common.md), [config](config.md), [ioc](ioc.md)
- Guide: [File Storage](../../crates/storage/guide/storage.md)

## Decisions

- `Storage::disk("s3")?` returns a `Result`, as Laravel for Rust (decided on 2026-12-25), and gives a `Disk`, cheap to clone. The functions of `Storage` itself, as `Storage::put()`, use the default disk, from `STORAGE_DISK`.
- The options of an action come after it, and `.await` runs it (decided on 2026-12-25): `disk.get_signed_url(&key).method(SignedUrlMethod::Put).content_type(&mime).expires_in(ttl).await?`, `disk.put(key, bytes).content_type("image/png").await?`, `disk.copy(a, b).to_disk("s3").await?`, `disk.list("users").limit(100).cursor(c).await?`.
- The options of the disks are `DiskConfig`, with their types: `DiskConfig::fs(root)`, `DiskConfig::s3(bucket)` and `DiskConfig::fake()`, then `.url()`, `.region()`, `.endpoint()`, `.path_style()` and `.credentials()`. The options of one call are `disk.with_options(|config| ...)`.
- A read of a part is a range of Rust: `.range(0..=1023)`.
- Moving a file is `move_to()`, as `move` is a word of Rust. `get()` is the text of the file, and `get_buffer()` its bytes.
- `list()` and `delete_all()` take a folder in every driver: `users/1` never reaches `users/10/a.png`. The cursor of `list()` is the last key of the page in every driver.
- A copy to another bucket goes as a stream, with the type and the metadata of the file, as a copy to another disk (decided on 2026-12-25).
- The JSON of `StatResult`, `ListResult` and `SignedUrlResult` is in `snake_case`, as `content_type`, `last_modified`, `next_cursor` and `expires_at` (decided on 2027-01-01).
- `S3Driver::client()` gives the `AmazonS3` of `object_store`.
- The errors are `StorageError`: `NotFound` (404, `E_FILE_NOT_FOUND_ERROR`), `NotConfigured`, `DriverNotFound` and `NotSupported`.
- The fake comes from the configuration (decided on 2026-12-25): `Config::set("storage.disks.s3", DiskConfig::fake())`. It is in every build and has no asserts: a test reads the disk. The files of each fake disk are kept apart while the program runs, and `DiskConfig::fake().fail("bucket down")` makes every action fail. `delete_all("")` clears a fake disk.
- A driver of the project implements the trait `Driver` and is created with `DriverFactory::create_driver(name, |disk, config| ...)`.
- Each action writes a `debug` event of `tracing`, with the disk and the key.
- `StorageProvider` builds the driver of each disk when the application starts, so a disk that cannot work stops it there. It never reaches S3.
- Without credentials, `s3` uses the variables `AWS_*` of the process and of `.env`, then web identity (EKS), ECS and EC2. It does not read `~/.aws/credentials` nor SSO (decided on 2026-12-25).
- `.acl()` is a second request, signed by `object_store`, as `object_store` sends no ACL. No project uses it.

## Compared with Laravel for Rust

| Athenna | Laravel for Rust |
| --- | --- |
| `Storage::disk("s3")?.put(key, bytes).await?` | `storage::disk("s3")?.put(key, bytes).await?` |
| `disk.get_stream(key)` and `disk.put_stream(key, reader)` | `read_stream()` and `write_stream()` |
| `disk.move_to(a, b).to_disk("s3")` | `local.move_to_disk_as(&s3, a, b)` |
| `disk.get_signed_url(key).expires_in(ttl)` | `storage::temporary_url(key, ttl)` |
| `disk.get_signed_url(key).method(SignedUrlMethod::Put).content_type("video/mp4")` | `temporary_upload_url_with_type(key, ttl, "video/mp4")` |
| `NotFound` answers `404` | `NotFound` answers `500`, unless the handler turns it into `404` |
| `Config::set("storage.disks.s3", DiskConfig::fake())` | `storage::fake("s3")`, with asserts |
| A `/` at the start of a key is left out | A key that starts with `/` is refused |
| `get()` has no limit | `get()` refuses files over 8 MiB |

## Security

- Every key is checked before any driver, even one of the project: a `..` part, a `\`, a control character and an empty key fail with `StorageError::InvalidKey`.
- In `fs`, a symbolic link that leads outside the root fails too: the folders that exist are checked before any folder is created, and `list()` never follows a link.
- The message of `NotFound` has the key, never the root of `fs` or the bucket. The credentials are `Secret`, so they never show up in a log, an error or a `Debug`.
- A signed URL lasts at most 7 days, checked before S3, with `StorageError::ExpiresTooLate`.
- `fs` has URLs with `http`, as the local disks of Laravel (decided on 2026-12-29). `DiskConfig::fs(root).mount("/documents")` serves the files of the disk under the path, after the routes and the files of `public/`, and before a fallback. A disk with `.public()` serves them to anybody, and its `url(key)` is `APP_URL` with the mount and the key, encoded part by part. A disk without it serves a file only with a URL of `get_signed_url()`, for `GET` only (a write needs a route of the application): `APP_URL/documents/key?expires=..&signature=..`, an HMAC-SHA256 with a key derived from `APP_KEY` (`athenna:storage:v1:signed-url`, never the one of the routes), over the path and the query as written, not the host, which a previous key still verifies; `content_disposition()` and `response_content_type()` go in the query, signed. The check comes before the folder is read, so a 403 (`E_INVALID_SIGNATURE`, `E_EXPIRED_SIGNATURE`) never tells which files exist, and `APP_SIGNED_URL_IGNORE` leaves out the names that mail clients add. `fs` without a `mount` fails with `NotSupported` (`get_signed_url without a mount`), and with PUT too. Without `APP_KEY`, or with a time that the clock does not hold, `StorageError::Sign`. The answer has `X-Content-Type-Options: nosniff` and `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox`, so a file of a user never runs as a page of the application, an HTML or XML file is downloaded as `application/octet-stream`, `Cache-Control` is `private, no-store` for a private disk, and a folder, `..`, or a link out of the root is a 404. The longest mount wins, as `/documents/private` before `/documents`.
- The type of a file comes from `.content_type()` or the extension of the key, never from the bytes. `put_from_url()` uses the type of the answer. Its documentation warns that a URL that a user typed reaches the internal network of the server.
- An error of `put_from_url()` never has the query of the URL, which may be signed.

## Performance and memory

- Each disk builds its driver once, and again only when its configuration changes. Up to 256 drivers are kept.
- The `FileStream` of `get_stream()` is an `AsyncRead` and a `Stream` of `Bytes`, in pieces of 8 KB at most, so `ctx.response.try_download_stream()` of `http` sends a file of S3 without keeping it in memory (decided with `http` on 2026-12-30).
- A stream to S3 goes in parts of 5 MiB, 4 at a time, so an upload uses about 20 MiB of memory whatever its size. A stream smaller than a part goes in one request. A failed stream cancels the upload.
- `fs` writes a file beside its place and renames it over the place: a reader never sees half of a file, a failed write keeps the old file, and `put()` and `move_to()` replace the file at the destination.
- `fs` lists only the folder of the list.
- `list()` of S3 is one request for each page, with `max-keys` and `start-after`. `delete_all()` deletes in requests of 1000 keys.
- `object_store` costs 168 crates, 6 MB and 34 s in release, against 244 crates, 10 MB and 76 s of the SDK of AWS (measured on 2026-12-25).

## Comes with other packages

- `http`: `UploadedFile::store()`, answers that download a file, and signed URLs for `fs`.
