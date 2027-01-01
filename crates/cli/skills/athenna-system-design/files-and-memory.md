# Files, memory and processor

## A large file

- **Do:** read and write it in parts, as a stream. Ten uploads of 500 MB in memory are 5 GB.
- **Do:** limit the size before you read it.
- **Better:** the browser sends it straight to the storage, with a signed URL.
- **Check what it is** by its first bytes, and not by its name.
- **Keep it in the storage,** and only its key in the database. The disk of a server disappears in a deploy.

## Many things at the same time

- **Do:** always have a limit. A list of 10,000 calls together ends the memory, or the other service.

## Heavy calculation

- **The sign:** the whole application stops for a moment, and not only one request.
- **Do:** run it with `tokio::task::spawn_blocking`, or in the background. The threads that serve requests must never be busy for long.
- **The same for code that waits without `await`,** as `std::fs` with a large file or `std::thread::sleep`.

## Memory that only grows

- **Do:** look for a list or a map that lives as long as the program. Give it a limit and a time, or use the cache, which has both.

## The disk fills up

- **Do:** give a time of life to logs, exports and temporary files, and delete them when the work fails too.

## Read more

- `athenna guide storage/storage#streaming-large-files`
- `athenna guide storage/storage#signed-urls`
- `athenna guide http/requests#upload-limits`
- `athenna guide http/requests#validating-files`
- `athenna guide http/responses#streamed-downloads`
- `athenna guide common/concurrency#limiting-concurrency`
