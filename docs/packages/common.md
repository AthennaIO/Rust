# common

> Helpers that the other packages and the applications share: identifiers, text, files, HTTP client and secrets.

- Crate: `athenna-common`
- In Rust: serde_json, tokio, uuid, ulid, url, base64, http, mime_guess, csv, serde-saphyr and reqwest. The last three are the `csv`, `yaml` and `http-client` features.
- Depends on: nothing
- Guide: the pages in [crates/common/guide](../../crates/common/guide), listed in [the menu](../../guide/menu.md)

## Decisions

- A helper is called with `::` and a name in `snake_case`, as `Is::uuid()`.
- `Exception` adds a status, a code, a help text and details to the errors of Rust, as explained in the architecture.
- `Str` has the helpers of texts, and `Str::uuid()`, `Str::ulid()` and `Str::otp()`.
- `#[derive(Enum)]` gives an enum of Rust the helpers of `Enum`, as `keys()` and `values()`.
- `Route` is outside the prelude, because `http` has a facade with the same name.
- `Path` has the shortcuts of the folders of a project, such as `Path::views()`.
- A list is a `Vec`, with the iterators of Rust. The few methods that Rust does not have are in the `List` trait, for any list: `unique()`, `unique_by()`, `group_by()`, `key_by()`, `random()` and `shuffle()`. `Number::average()` gives the average of a list.
- The options of a call are methods after it, ended by `.await`: `Folder::new("src").load().without_sub().await?`, so each call accepts only its own options. A sync call ends with `.sync()`. A struct with `Default` is only for data, as `FilterOptions`.
- The type checks of `Is` and the helpers of `Json`, `Clean` and `Filters` work on `serde_json::Value`, which is the JSON of Rust.
- The keys of `Json::to_camel_case()` and `Json::to_snake_case()` have rules of their own, because they are the fields of the APIs: a number is a word of its own, so `address2` is `address_2`, and accents are removed, so `descrição` is `descricao`. `Str` keeps the letters with accents, and a `_` before a word that starts with a number: `line_1` is `line_1` in `camelCase`, so it comes back the same.
- The keys of the JSON are in `snake_case` (decided on 2027-01-01): `order_by` in `FilterOptions`, `created_at` and `file_size` in `File` and `Folder`, `other_infos` in `Exception`, and `api_resources` in `PathDirs`. In Node.js they are in `camelCase`.
- The field `where` of `FilterOptions` is `wheres`, because `where` is a reserved word of Rust. In JSON it is `where`.
- Moving a file is `file.move_to()`, and the folder of static files is `Path::static_files()`, as `move` and `static` are words of Rust.
- A color is `Color::yellow().bold().paint("text")`, and the style of an HTTP method is `Color::method_style("GET")`.
- `Exec::command()` returns a command that runs when it is awaited, with its options as methods: `Exec::command("git status").cwd("app").await?`. `Exec::install()` runs `cargo add`, and a download is `HttpClient::download()`.
- `File::new(path)` never fails: `load()` returns the error when the file does not exist.
- A relative path starts where the program runs.
- For an invalid JSON, `File::get_content_as_json()` returns an error that says why.
- `Parser::time_to_ms()` and `Parser::byte_to_size()` return an error for a text that is not a time or a size, as `1KiB`.
- `HttpClient` is the `http-client` feature, over reqwest. The body of an answer is read with `response.json::<User>()?`, `text()` or `bytes()`. Every request sends `accept: application/json`, unless another `accept` is set. `stream()` and `download()` leave it out.
- The HTTP client trusts the certificates of the system, as the browsers do, so a Docker image needs the package `ca-certificates`, which `rust:slim` has and `debian:slim` does not. Without it, every request fails, even to `http://`, with an error that says to install it.
- The `ClientStream` of `stream()` is an `AsyncRead` and a `Stream` of `Bytes`, in pieces of 8 KB at most, so `http` sends it as a download without keeping it in memory (decided with `http` on 2026-12-30).
- The hooks are `before_request()` and `after_response()`.
- `HttpClient::fake()` answers the requests in a test, approved with the plan of `test` on 2026-12-24. It exists only with the feature `testing`, which `athenna-test` turns on. A pattern answers with a status, a text, JSON, a sequence, a failed connection or a function. A request that matches no pattern goes to the network. It runs where the request would be sent, so the retries and the hooks work as always.
- A status from 400 to 599 is an error, `CommonError::HttpStatus`, with the answer inside, unless `.throw_http_errors(false)`. A `GET`, `PUT`, `HEAD` or `DELETE` is tried 2 more times, and on a redirect only 303 becomes a `GET`.
- `body()` sets the whole body and `input(key, value)` one field, `header()` one header and `headers()` many, and `query()` one param of the query and `search_params()` many, because Rust has no overloads. `retry()` takes the limit: `retry(3)`.
- `when()` takes a `bool`, because Rust has no truthy values, and `when_some(id, ...)` runs with the value of an `Option`.
- `Route::create_matcher()` returns a `RouteMatcher` with `is_match()`.
- The module `stream` has what builds and changes streams: `futures_util::stream`, with `iter()` and `StreamExt`, and the macros `stream!` and `try_stream!` of `async-stream`, which write a stream with `yield`, as Laravel for Rust has `laravel::stream` (decided with `http` on 2026-12-30).
- A wrong escape in a path or a query, as `%zz`, stays as it is in the helpers of `Route`, as `Url::decode_path()` does.
- `ExceptionHandler` lives in `http` and `artisan`, which handle the errors of requests and commands, each with its own context.
- `Exec` finds the program in `PATH` itself when the command has another working folder (`cwd`). Rust's standard library, on macOS, starts the program twice when a relative folder of `PATH` (such as `bin`) exists in both places; with a whole path it starts it once.
- `Exception` is `Clone`, and the error it wraps is shared by the clones, so a mock in a test may answer every call with the same `reject(error)`.

## Security

- Random texts, codes and tokens always come from the operating system.
- The HTTP client starts with 30 seconds to connect, 30 seconds without receiving data when the request has no `timeout()`, and 10 redirects at most.
- An error of the HTTP client shows the URL without its query and its password, which may have tokens.
- The basic authentication is added after the hooks of `before_request`, so a log never sees the password. A redirect to another site drops it, with the headers `authorization` and `cookie`, and so does a redirect from `https` to `http`. Other headers, such as an API key, go on.
- A download is written next to its path and only then moved to it, and the partial file is removed even when the download stops in the middle.
- The HTTP client ignores the proxies of the environment, such as `HTTPS_PROXY`.
- `CommonError::RouteMatch` does not repeat the path, which may have a token.
- Add the secret type that prints as `***`.
- `Parser::json_to_html()` escapes the values of the attributes, and `Parser::link_to_href()` escapes the whole text.
- The password of `Parser::db_url_to_connection_obj()` is a `Secret`, and the URL never goes to an error message.
- A YAML text with aliases inside aliases is refused, instead of using all the memory.
- `Json::set()` ignores an index more than 1,000 positions after the end of a list, so a path from a request cannot use all the memory.
- `Exec::command()` never goes through a shell, so `&&`, `|` and `$HOME` from a user are only text. `Exec::shell()` says in its docs that it never receives something from a user.
- A failed command never shows its arguments in the error, because they may have a token.
- A command that is dropped, as by a timeout, stops its program, instead of leaving it running. The programs that it started in turn, as the ones of a shell, may keep running.
- `Folder` does not follow a link to a folder, so a loop of links cannot hang it, and it refuses to copy a folder inside itself.
- `File::copy()` refuses to copy a file onto itself, which would empty it, and `move_to()` never mixes a folder into another one that is already there.

## Performance and memory

- Each group of helpers is a module, and the heavy ones are features.

## Parts

1. **Done:** `Str`, `Is`, `Number`, `Exception`, `Enum` and `Secret`.
2. **Done:** `sleep()`, `Timeout`, `Retry`, the time of `Parser`, and `concurrently`.
3. **Done:** `Json`, `ObjectBuilder`, `Parser`, `Clean`, `Filters`, pagination and `List`.
4. **Done:** `Path`, `File`, `Folder`, `Exec`, `Color`, `Exception::prettify()` and the CSV stream of `Parser`.
5. **Done:** `HttpClient`, `Url` and `Route`. Only the conversion to a resource is missing, which comes with `resource`.
6. **Done:** `Clock::now()`, a `Timestamp` to the microsecond, and `athenna::time` with the types of jiff. With `testing`, `Clock::travel()`, `travel_to()`, `freeze()` and `travel_back()` stop the clock at a time, as Laravel, until the test goes back.

## Decided

- The dates are jiff, chosen in the plan of the models of `database` (2027-01-01), as Laravel for Rust. The clock is `Clock`, a facade, and not `Time`, which is a type of jiff.
- Moving the other packages from `Timestamp::now()` and `SystemTime::now()` to `Clock::now()`, and a rule of the lint against them, come after the commits of the other sessions.
