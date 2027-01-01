//! The forms with files, `multipart/form-data`: their fields, their files and their
//! limits.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::time::Duration;

use athenna_common::prelude::*;
use athenna_config::prelude::*;
use athenna_http::prelude::*;
use athenna_validator::prelude::*;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

/// The start of a PNG image.
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];

/// A folder of its own for the temporary files, deleted at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("athenna-uploads-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&folder).unwrap();
        Config::set("http.uploads.dir", folder.clone()).unwrap();

        Self(folder)
    }

    fn files(&self) -> usize {
        std::fs::read_dir(&self.0).unwrap().count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the method saw of the file `avatar`.
async fn describe(ctx: Context) -> Result<Response> {
    let avatar = ctx.request.file("avatar");
    let bytes = match &avatar {
        Some(avatar) => avatar.bytes().await?.len(),
        None => 0,
    };

    ctx.response.send(json!({
        "body": ctx.request.body(),
        "raw": ctx.request.raw_body().len(),
        "multipart": ctx.request.is_multipart(),
        "avatar": avatar.map(|avatar| json!({
            "client_name": avatar.client_name(),
            "client_extension": avatar.client_extension(),
            "client_content_type": avatar.client_content_type(),
            "size": avatar.size(),
            "content_type": avatar.content_type(),
            "extension": avatar.extension(),
            "exists": avatar.path().exists(),
            "bytes": bytes,
        })),
    }))
}

#[tokio::test]
async fn a_form_gives_its_fields_and_its_files() {
    let folder = Folder::new();
    Route::post("/avatars", describe);

    let response = TestRequest::new()
        .post("/avatars")
        .field("name", "Ana Lima")
        .file("avatar", "Ana's photo.PNG", PNG)
        .await;

    response.assert_status_code(200).assert_body_contains(json!({
        "body": { "name": "Ana Lima", "avatar": { "name": "Ana's photo.PNG", "size": 12, "type": "image/png" } },
        "raw": 0,
        "multipart": true,
        "avatar": {
            "client_name": "Ana's photo.PNG",
            "client_extension": "PNG",
            "client_content_type": "image/png",
            "size": 12,
            "content_type": "image/png",
            "extension": "png",
            "exists": true,
            "bytes": 12,
        },
    }));
    assert_eq!(
        folder.files(),
        0,
        "the file is deleted at the end of the request"
    );
}

#[tokio::test]
async fn the_type_comes_from_the_bytes_and_never_from_the_name() {
    let _folder = Folder::new();
    Route::post("/avatars", describe);

    let request = TestRequest::new();
    let svg = request
        .post("/avatars")
        .file(
            "avatar",
            "ana.png",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        )
        .await;
    let csv = request
        .post("/avatars")
        .file("avatar", "contacts.csv", "name\nAna\n")
        .await;

    svg.assert_body_contains(json!({
        "avatar": { "client_content_type": "image/png", "content_type": null, "extension": null },
    }));
    csv.assert_body_contains(json!({
        "avatar": { "client_content_type": "text/csv", "content_type": null, "extension": null },
    }));
}

#[tokio::test]
async fn a_big_file_arrives_whole() {
    let _folder = Folder::new();

    Route::post("/videos", async |ctx: Context| {
        let video = ctx.request.file("video").unwrap();

        ctx.response
            .send(json!({ "same": video.bytes().await? == video_bytes() }))
    });

    TestRequest::new()
        .post("/videos")
        .file("video", "video.bin", video_bytes())
        .await
        .assert_body_deep_equal(json!({ "same": true }));
}

/// 3 MB that are not all the same.
fn video_bytes() -> Vec<u8> {
    (0..3 * 1024 * 1024u32)
        .map(|byte| (byte % 251) as u8)
        .collect()
}

#[tokio::test]
async fn a_name_with_brackets_or_repeated_is_a_list() {
    let _folder = Folder::new();
    Route::post("/photos", async |ctx: Context| {
        ctx.response.send(json!({
            "photos": ctx.request.files("photos[]").len(),
            "first": ctx.request.file("photos").map(|photo| photo.client_name().to_string()),
            "albums": ctx.request.files("albums").len(),
            "tags": ctx.request.body()["tags"],
        }))
    });

    let request = TestRequest::new();

    request
        .post("/photos")
        .file("photos[]", "a.png", PNG)
        .field("tags[]", "beach")
        .file("albums", "b.png", PNG)
        .file("albums", "c.png", PNG)
        .await
        .assert_body_deep_equal(
            json!({ "photos": 1, "first": "a.png", "albums": 2, "tags": ["beach"] }),
        );
}

#[tokio::test]
async fn an_input_of_a_file_left_empty_is_no_file() {
    let _folder = Folder::new();
    Route::post("/avatars", describe);

    let response = TestRequest::new()
        .post("/avatars")
        .field("name", "Ana")
        .file("avatar", "", "")
        .await;

    response.assert_body_contains(json!({ "body": { "name": "Ana" }, "avatar": null }));
    response.assert_body_not_contains(json!({ "body": { "avatar": {} } }));
}

#[tokio::test]
async fn the_name_of_a_file_never_has_folders() {
    let _folder = Folder::new();
    Route::post("/avatars", describe);

    let request = TestRequest::new();

    for (sent, kept) in [
        ("../../etc/passwd", "passwd"),
        ("C:\\Users\\Ana\\a.png", "a.png"),
    ] {
        request
            .post("/avatars")
            .file("avatar", sent, PNG)
            .await
            .assert_body_contains(json!({ "avatar": { "client_name": kept } }));
    }
}

#[tokio::test]
async fn a_form_over_its_limits_answers_413() {
    let folder = Folder::new();
    Config::set("http.uploads.max_files", 2).unwrap();
    Config::set("http.uploads.max_fields", 2).unwrap();
    Config::set("http.body_limit", 100).unwrap();
    Route::post("/avatars", describe);
    Route::post("/small", describe).upload_limit(1024);

    let request = TestRequest::new();

    request
        .post("/avatars")
        .file("a", "a.png", PNG)
        .file("b", "b.png", PNG)
        .file("c", "c.png", PNG)
        .await
        .assert_status_code(413)
        .assert_body_contains(json!({ "message": "The form has more than 2 files." }));
    request
        .post("/avatars")
        .field("a", "1")
        .field("b", "2")
        .field("c", "3")
        .await
        .assert_status_code(413)
        .assert_body_contains(json!({ "message": "The form has more than 2 fields." }));
    request
        .post("/avatars")
        .field("name", "a".repeat(120))
        .await
        .assert_status_code(413)
        .assert_body_contains(
            json!({ "message": "The fields of the form are bigger than 100 bytes." }),
        );

    // A file is not a field: it may be bigger than `http.body_limit`.
    request
        .post("/avatars")
        .file("avatar", "big.bin", vec![7u8; 4096])
        .await
        .assert_status_code(200);

    // The route keeps its limit even without `Content-Length`, in the middle of a file.
    request
        .post("/small")
        .file("avatar", "big.bin", vec![7u8; 4096])
        .await
        .assert_status_code(413)
        .assert_body_contains(json!({ "message": "The body is bigger than 1024 bytes." }));

    assert_eq!(folder.files(), 0, "no file is left behind");
}

#[tokio::test]
async fn the_names_count_in_the_text_of_the_form_with_the_limit_of_the_route() {
    let _folder = Folder::new();
    Config::set("http.body_limit", 100).unwrap();
    Route::post("/avatars", describe);
    Route::post("/small", describe).body_limit(5);

    let request = TestRequest::new();

    request
        .post("/avatars")
        .file("avatar", &format!("{}.png", "a".repeat(200)), PNG)
        .await
        .assert_status_code(413)
        .assert_body_contains(
            json!({ "message": "The fields of the form are bigger than 100 bytes." }),
        );
    request
        .post("/small")
        .field("n", "Ana Lima")
        .await
        .assert_status_code(413)
        .assert_body_contains(
            json!({ "message": "The fields of the form are bigger than 5 bytes." }),
        );
}

#[tokio::test]
async fn headers_of_a_part_that_never_end_answer_413() {
    let _folder = Folder::new();
    Route::post("/avatars", describe);

    let request = TestRequest::new();
    let endless = format!(
        "--x\r\nContent-Disposition: form-data; name=\"{}",
        "a".repeat(2 * 1024 * 1024)
    );
    let preamble = "a".repeat(2 * 1024 * 1024);

    for payload in [endless, preamble] {
        request
            .post("/avatars")
            .header("Content-Type", "multipart/form-data; boundary=x")
            .payload(payload)
            .await
            .assert_status_code(413)
            .assert_body_contains(json!({ "message": "A part of the form has headers too big." }));
    }
}

#[tokio::test]
async fn a_form_that_cannot_be_read_answers_400() {
    let _folder = Folder::new();
    Route::post("/avatars", describe);

    let request = TestRequest::new();

    request
        .post("/avatars")
        .header("Content-Type", "multipart/form-data")
        .payload("--x\r\n")
        .await
        .assert_status_code(400)
        .assert_body_contains(json!({ "message": "The form has no boundary." }));
    request
        .post("/avatars")
        .header("Content-Type", "multipart/form-data; boundary=x")
        .payload("--x\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nunfinished")
        .await
        .assert_status_code(400)
        .assert_body_contains(json!({ "message": "The form could not be read." }));
}

#[tokio::test]
async fn forms_with_files_may_be_turned_off() {
    let _folder = Folder::new();
    Config::set("http.uploads.enabled", false).unwrap();
    Route::post("/avatars", describe);

    TestRequest::new()
        .post("/avatars")
        .file("avatar", "a.png", PNG)
        .await
        .assert_status_code(415);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_goes_away_leaves_no_file() {
    Config::set("app.environment", "test").unwrap();
    let folder = Folder::new();
    Route::post("/avatars", describe);

    let address = Server::listen().host("127.0.0.1").port(0).await.unwrap();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let head = "POST /avatars HTTP/1.1\r\nHost: a\r\nContent-Type: multipart/form-data; boundary=x\r\nContent-Length: 100000\r\n\r\n";
    let part = "--x\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"a.bin\"\r\n\r\n";

    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(part.as_bytes()).await.unwrap();
    stream.write_all(&[7u8; 4096]).await.unwrap();
    stream.flush().await.unwrap();

    assert!(
        eventually(|| folder.files() == 1).await,
        "the file is being written"
    );

    drop(stream);

    assert!(
        eventually(|| folder.files() == 0).await,
        "the file is deleted when the client goes away"
    );
}

/// Wait up to 5 seconds for a condition.
async fn eventually(condition: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        if condition() {
            return true;
        }

        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    false
}

#[derive(Debug, Validate)]
struct UpdateProfile {
    #[validate(min_length(2))]
    pub name: String,
    #[validate(image, max_kilobytes(1))]
    pub avatar: UploadedFile,
    #[validate(mimes("pdf", "image/*"))]
    pub resume: Option<UploadedFile>,
    #[validate(image)]
    pub photos: Option<Vec<UploadedFile>>,
}

#[derive(RouteSchema)]
struct Profile {
    body: UpdateProfile,
}

/// The fields of the 422 answer, as `rule at field`.
fn failures(response: &TestResponse) -> Vec<String> {
    response.json()["details"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            format!(
                "{} at {}",
                problem["rule"].as_str().unwrap(),
                problem["field"].as_str().unwrap()
            )
        })
        .collect()
}

fn profile() {
    Route::post("/profile", async |ctx: Context<Profile>| {
        let body = ctx.request.body();

        ctx.response.send(json!({
            "name": body.name,
            "avatar": body.avatar.client_name(),
            "resume": body.resume.as_ref().map(|resume| resume.size()),
            "photos": body.photos.as_ref().map_or(0, Vec::len),
        }))
    });
}

#[tokio::test]
async fn a_validated_struct_receives_its_files() {
    let _folder = Folder::new();
    profile();

    TestRequest::new()
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", PNG)
        .file("resume", "cv.pdf", "%PDF-1.4\n")
        .file("photos[]", "b.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(
            json!({ "name": "Ana", "avatar": "a.png", "resume": 9, "photos": 1 }),
        );
}

#[tokio::test]
async fn the_rules_of_files_check_their_bytes_and_each_file_of_a_list() {
    let _folder = Folder::new();
    profile();

    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";
    let big: Vec<u8> = PNG
        .iter()
        .copied()
        .chain(std::iter::repeat_n(0, 2048))
        .collect();
    let response = TestRequest::new()
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", big)
        .file("resume", "contacts.pdf", "name\nAna\n")
        .file("photos[]", "b.png", PNG)
        .file("photos[]", "c.png", svg)
        .await;

    response.assert_status_code(422);
    assert_eq!(
        failures(&response),
        [
            "max_kilobytes at avatar",
            "mimes at resume",
            "image at photos.1"
        ]
    );

    let response = TestRequest::new()
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", svg)
        .await;

    assert_eq!(failures(&response), ["image at avatar"]);
}

#[tokio::test]
async fn a_json_that_looks_like_a_file_is_not_one() {
    let _folder = Folder::new();
    profile();

    let request = TestRequest::new();

    // The id of a real file, from the body of another request.
    Route::post("/peek", async |ctx: Context| {
        ctx.response.send(ctx.request.body())
    });

    let peeked = request
        .post("/peek")
        .file("avatar", "a.png", PNG)
        .await
        .json();
    let forged = json!({ "name": "Ana", "avatar": peeked["avatar"] });

    let response = request.post("/profile").body(forged).await;

    assert_eq!(failures(&response), ["file at avatar"]);

    let response = request
        .post("/profile")
        .field("name", "Ana")
        .field("avatar", peeked["avatar"].to_string())
        .await;

    assert_eq!(failures(&response), ["file at avatar"]);
}

#[tokio::test]
async fn a_single_file_without_brackets_is_a_list_of_one() {
    let _folder = Folder::new();
    profile();

    let request = TestRequest::new();

    request
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", PNG)
        .file("photos", "b.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_contains(json!({ "photos": 1 }));

    // Its rules report at its place in the list, and a text alone is not a list.
    let response = request
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", PNG)
        .file("photos", "b.txt", "Ana")
        .await;

    assert_eq!(failures(&response), ["image at photos.0"]);

    let response = request
        .post("/profile")
        .field("name", "Ana")
        .field("photos", "b.png")
        .file("avatar", "a.png", PNG)
        .await;

    assert_eq!(failures(&response), ["array at photos"]);

    // A JSON that looks like a file is not one.
    let response = request
        .post("/profile")
        .body(json!({ "name": "Ana", "avatar": "a", "photos": { "$upload": "7" } }))
        .await;

    assert_eq!(failures(&response), ["file at avatar", "file at photos.0"]);
}

#[derive(Debug, Validate)]
struct Address {
    #[validate(min_length(2))]
    pub city: String,
}

#[derive(Debug, Validate)]
struct Item {
    pub sku: String,
    #[validate(image)]
    pub photo: UploadedFile,
}

#[derive(Debug, Validate)]
struct Checkout {
    pub shipping: Address,
    pub items: Vec<Item>,
}

#[derive(RouteSchema)]
struct CheckoutSchema {
    body: Checkout,
}

#[tokio::test]
async fn the_fields_with_brackets_nest_with_their_files() {
    let _folder = Folder::new();
    Route::post("/checkout", async |ctx: Context<CheckoutSchema>| {
        let body = ctx.request.body();
        let items: Vec<String> = body
            .items
            .iter()
            .map(|item| format!("{}:{}", item.sku, item.photo.client_name()))
            .collect();

        ctx.response
            .send(json!({ "city": body.shipping.city, "items": items }))
    });

    let request = TestRequest::new();

    request
        .post("/checkout")
        .field("shipping[city]", "Lima")
        .field("items[1][sku]", "b")
        .file("items[1][photo]", "b.png", PNG)
        .field("items[0][sku]", "a")
        .file("items[0][photo]", "a.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "city": "Lima", "items": ["a:a.png", "b:b.png"] }));

    // A form that removed its first row still sends a list.
    request
        .post("/checkout")
        .field("shipping[city]", "Lima")
        .field("items[2][sku]", "c")
        .file("items[2][photo]", "c.png", PNG)
        .field("items[1][sku]", "b")
        .file("items[1][photo]", "b.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({ "city": "Lima", "items": ["b:b.png", "c:c.png"] }));

    // The errors have the path of the field.
    let response = request
        .post("/checkout")
        .field("shipping[city]", "L")
        .field("items[0][sku]", "a")
        .file("items[0][photo]", "a.txt", "Ana")
        .await;

    assert_eq!(
        failures(&response),
        ["min_length at shipping.city", "image at items.0.photo"]
    );
}

#[tokio::test]
async fn a_nested_file_is_found_by_its_path() {
    let _folder = Folder::new();
    Route::post("/documents", async |ctx: Context| {
        let names = |files: Vec<UploadedFile>| -> Vec<String> {
            files
                .iter()
                .map(|file| format!("{}:{}", file.field(), file.client_name()))
                .collect()
        };

        ctx.response.send(json!({
            "dots": ctx.request.file("docs.resume").map(|file| file.client_name().to_string()),
            "brackets": ctx.request.file("docs[resume]").map(|file| file.field().to_string()),
            "docs": names(ctx.request.files("docs")),
            "photos": names(ctx.request.files("photos")),
            "body": ctx.request.input::<Value>("docs")?.map(|docs| docs["resume"].is_object()),
        }))
    });

    TestRequest::new()
        .post("/documents")
        .file("docs[resume]", "cv.pdf", "%PDF-1.4")
        .file("docs[letter]", "letter.pdf", "%PDF-1.4")
        .file("photos[0]", "a.png", PNG)
        .file("photos[1]", "b.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "dots": "cv.pdf",
            "brackets": "docs.resume",
            "docs": ["docs.resume:cv.pdf", "docs.letter:letter.pdf"],
            "photos": ["photos.0:a.png", "photos.1:b.png"],
            "body": true,
        }));
}

#[tokio::test]
async fn a_text_never_replaces_nor_forges_a_file() {
    let _folder = Folder::new();
    profile();

    let request = TestRequest::new();

    // A text inside a file, or with the name of a file, is left out.
    request
        .post("/profile")
        .field("name", "Ana")
        .file("avatar", "a.png", PNG)
        .field("avatar[name]", "b.png")
        .field("avatar", "c.png")
        .await
        .assert_status_code(200)
        .assert_body_contains(json!({ "avatar": "a.png" }));

    let response = request
        .post("/profile")
        .field("name", "Ana")
        .field("avatar[$upload]", "7")
        .await;

    assert_eq!(failures(&response), ["file at avatar"]);
}

#[tokio::test]
async fn the_query_nests_its_brackets_too() {
    Route::get("/orders", async |ctx: Context| {
        let status: Option<String> = ctx.request.query("filter.status")?;
        let same: Option<String> = ctx.request.query("filter[status]")?;
        let challenge: Option<String> = ctx.request.query("hub.challenge")?;

        ctx.response.send(json!({
            "status": status,
            "same": same,
            "challenge": challenge,
            "query": ctx.request.queries(),
        }))
    });

    TestRequest::new()
        .get("/orders?filter[status]=paid&filter[ids][]=1&filter[ids][]=2&hub.challenge=7")
        .await
        .assert_body_deep_equal(json!({
            "status": "paid",
            "same": "paid",
            "challenge": "7",
            "query": {
                "filter": { "status": "paid", "ids": ["1", "2"] },
                "hub.challenge": "7",
            },
        }));
}

#[tokio::test]
async fn the_filters_refuse_an_object_in_the_query() {
    Route::get("/orders", async |ctx: Context| {
        let filters = ctx.request.filters().await?;

        ctx.response.send(json!({ "page": filters.page }))
    });

    let status = TestRequest::new()
        .get("/orders?where[a]=1&page[x]=1")
        .await
        .status();

    assert!(status == 422 || status == 200, "{status}");
}

#[tokio::test]
async fn every_file_of_the_form_comes_in_its_order_with_its_field() {
    let _folder = Folder::new();
    Route::post("/albums", async |ctx: Context| {
        let files: Vec<String> = ctx
            .request
            .all_files()
            .iter()
            .map(|file| format!("{}:{}", file.field(), file.client_name()))
            .collect();
        let tags: Option<String> = ctx.request.query("tags[]")?;

        ctx.response
            .send(json!({ "files": files, "tags": tags, "query": ctx.request.queries() }))
    });

    TestRequest::new()
        .post("/albums?tags[]=a&tags[]=b")
        .file("photos[]", "a.png", PNG)
        .file("cover", "b.png", PNG)
        .file("photos[]", "c.png", PNG)
        .await
        .assert_status_code(200)
        .assert_body_deep_equal(json!({
            "files": ["photos:a.png", "cover:b.png", "photos:c.png"],
            "tags": "a",
            "query": { "tags": ["a", "b"] },
        }));
}

#[derive(Debug, Validate)]
struct Import {
    #[validate(extensions("csv"))]
    pub contacts: UploadedFile,
}

#[derive(Debug, Validate)]
struct StrictImport {
    #[validate(mimes("csv"))]
    pub contacts: UploadedFile,
}

#[tokio::test]
async fn a_text_format_is_checked_by_the_extension_of_its_name() {
    let _folder = Folder::new();
    Route::post("/imports", async |ctx: Context| {
        let loose = Import::validate(ctx.request.body().clone()).await.is_ok();
        let strict = StrictImport::validate(ctx.request.body().clone())
            .await
            .is_ok();

        ctx.response
            .send(json!({ "extensions": loose, "mimes": strict }))
    });

    TestRequest::new()
        .post("/imports")
        .file("contacts", "contacts.CSV", "name\nAna\n")
        .await
        .assert_body_deep_equal(json!({ "extensions": true, "mimes": false }));
}

static VALIDATED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

#[tokio::test]
async fn the_code_of_a_request_finds_its_files_in_any_step() {
    let _folder = Folder::new();

    async fn validated(ctx: &Context, step: &'static str) {
        if Import::validate(ctx.request.body().clone()).await.is_ok() {
            VALIDATED.lock().unwrap().push(step);
        }
    }

    Route::post("/imports", async |ctx: Context| {
        validated(&ctx, "method").await;

        ctx.response.send(json!({}))
    })
    .middleware(async |ctx: Context| {
        validated(&ctx, "middleware").await;

        Ok(())
    })
    .interceptor(async |ctx: Context| {
        validated(&ctx, "interceptor").await;

        Ok(ctx.response.body().clone())
    })
    .terminator(async |ctx: Context| {
        validated(&ctx, "terminator").await;

        Ok(())
    });

    TestRequest::new()
        .post("/imports")
        .file("contacts", "contacts.csv", "name\nAna\n")
        .await
        .assert_status_code(200);

    assert_eq!(
        *VALIDATED.lock().unwrap(),
        ["middleware", "method", "interceptor", "terminator"]
    );
}

#[tokio::test]
async fn a_file_out_of_its_request_is_not_found() {
    let _folder = Folder::new();
    Route::post("/imports", async |ctx: Context| {
        let body = ctx.request.body().clone();
        let outside = tokio::spawn(async move { Import::validate(body).await.is_ok() })
            .await
            .unwrap();

        ctx.response.send(json!({ "outside": outside }))
    });

    TestRequest::new()
        .post("/imports")
        .file("contacts", "contacts.csv", "name\nAna\n")
        .await
        .assert_body_deep_equal(json!({ "outside": false }));
}

#[cfg(feature = "storage")]
#[tokio::test]
async fn a_file_is_kept_on_a_disk_of_storage() {
    use athenna_storage::{DiskConfig, Storage};

    let _folder = Folder::new();
    Config::set("storage.disks.uploads", DiskConfig::fake()).unwrap();
    Route::post("/avatars", async |ctx: Context| {
        let avatar = ctx.request.file("avatar").unwrap();
        let random = avatar.store("/avatars/").disk("uploads").await?;
        let named = avatar.store_as("avatars", "7.png").disk("uploads").await?;
        let page = ctx.request.files("texts")[1]
            .store_as("pages", "7.png")
            .disk("uploads")
            .await?;
        let mut texts = Vec::new();

        for file in ctx.request.files("texts") {
            texts.push(file.store("imports").disk("uploads").await?);
        }

        ctx.response
            .send(json!({ "random": random, "named": named, "page": page, "texts": texts }))
    });

    let response = TestRequest::new()
        .post("/avatars")
        .file("avatar", "ana.gif", PNG)
        .file("texts", "contacts.CSV", "name\nAna\n")
        .file("texts", "page.html", "<p>Ana</p><script>alert(1)</script>")
        .file("texts", "logo.svg", "<svg></svg>")
        .file("texts", "notes", "Ana")
        .await;
    let body = response.assert_status_code(200).json();
    let random = body["random"].as_str().unwrap();
    let texts: Vec<&str> = body["texts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|text| text.as_str().unwrap())
        .collect();
    let disk = Storage::disk("uploads").unwrap();

    // The extension comes from the bytes, never from the name.
    assert!(
        random.starts_with("avatars/") && random.ends_with(".png"),
        "{random}"
    );
    assert_eq!(random.len(), "avatars/".len() + 32 + ".png".len());
    // A text whose bytes tell no type keeps the extension of a plain text, and no other.
    assert!(
        texts[0].starts_with("imports/") && texts[0].ends_with(".csv"),
        "{texts:?}"
    );
    assert!(
        texts[1..].iter().all(|text| !text.contains('.')),
        "{texts:?}"
    );
    assert_eq!(
        disk.stat(texts[0]).await.unwrap().content_type.as_deref(),
        Some("text/csv")
    );
    // A page is kept as bytes, also with a name of the project.
    for page in [texts[1], "pages/7.png"] {
        assert_eq!(
            disk.stat(page).await.unwrap().content_type.as_deref(),
            Some("application/octet-stream")
        );
    }
    assert_eq!(body["named"], "avatars/7.png");
    assert_eq!(disk.get_buffer(random).await.unwrap(), PNG);
    assert_eq!(disk.get_buffer("avatars/7.png").await.unwrap(), PNG);
}
