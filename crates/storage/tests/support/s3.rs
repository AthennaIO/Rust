//! A small S3 on 127.0.0.1, with the files in memory, so the tests of the driver `s3`
//! never use the internet. It answers with the bucket in the path, and keeps each
//! request, so a test checks what the driver sent.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use athenna_common::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A request that the server received.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// The path, as it was sent, without the query.
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

/// A file of the server, with the headers that it answers.
#[derive(Debug, Clone)]
pub struct Object {
    pub body: Vec<u8>,
    pub headers: BTreeMap<String, String>,
}

/// An upload in parts: the headers of the file and its parts, by number.
type Upload = (BTreeMap<String, String>, BTreeMap<u32, Vec<u8>>);

#[derive(Default)]
struct State {
    /// The files, by bucket and key.
    objects: BTreeMap<(String, String), Object>,
    /// The parts of the uploads in parts, by their id.
    uploads: HashMap<String, Upload>,
    requests: Vec<Request>,
}

/// The server.
#[derive(Clone)]
pub struct S3 {
    pub url: String,
    state: Arc<Mutex<State>>,
}

impl S3 {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = S3 {
            url: format!("http://127.0.0.1:{port}"),
            state: Arc::default(),
        };
        let running = server.clone();

        tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                let server = running.clone();

                tokio::spawn(async move { server.answer(socket).await });
            }
        });

        server
    }

    /// The requests received, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.state.lock().unwrap().requests.clone()
    }

    /// The last request of a method.
    pub fn last(&self, method: &str) -> Request {
        self.requests()
            .into_iter()
            .rev()
            .find(|request| request.method == method)
            .unwrap()
    }

    /// A file of a bucket.
    pub fn object(&self, bucket: &str, key: &str) -> Option<Object> {
        self.state
            .lock()
            .unwrap()
            .objects
            .get(&(bucket.to_string(), key.to_string()))
            .cloned()
    }

    /// The keys of a bucket.
    pub fn keys(&self, bucket: &str) -> Vec<String> {
        self.state
            .lock()
            .unwrap()
            .objects
            .keys()
            .filter(|(name, _)| name == bucket)
            .map(|(_, key)| key.clone())
            .collect()
    }

    /// Put a file in a bucket, as if another program wrote it.
    pub fn insert(&self, bucket: &str, key: &str, body: &[u8], content_type: &str) {
        let mut headers = BTreeMap::new();

        headers.insert("content-type".to_string(), content_type.to_string());
        self.state.lock().unwrap().objects.insert(
            (bucket.to_string(), key.to_string()),
            Object {
                body: body.to_vec(),
                headers,
            },
        );
    }

    async fn answer(&self, mut socket: TcpStream) {
        let Some(request) = read(&mut socket).await else {
            return;
        };
        let (status, headers, body) = self.handle(&request);

        self.state.lock().unwrap().requests.push(request);
        send(&mut socket, status, &headers, &body).await;
    }

    fn handle(&self, request: &Request) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let path = request.path.trim_start_matches('/');
        let (bucket, key) = match path.split_once('/') {
            Some((bucket, key)) => (bucket.to_string(), Url::decode_path(key)),
            None => (path.to_string(), String::new()),
        };
        let has = |name: &str| request.query.contains_key(name);
        let mut state = self.state.lock().unwrap();
        let id = (bucket.clone(), key.clone());

        match (request.method.as_str(), key.is_empty()) {
            ("GET", true) if has("list-type") => {
                let prefix = request.query.get("prefix").cloned().unwrap_or_default();
                let after = request
                    .query
                    .get("continuation-token")
                    .or(request.query.get("start-after"))
                    .cloned()
                    .unwrap_or_default();
                let limit: usize = request
                    .query
                    .get("max-keys")
                    .map_or(1000, |limit| limit.parse().unwrap());
                let found: Vec<_> = state
                    .objects
                    .iter()
                    .filter(|((name, key), _)| {
                        *name == bucket && key.starts_with(&prefix) && *key > after
                    })
                    .map(|((_, key), object)| (key.clone(), object.body.len()))
                    .collect();
                let truncated = found.len() > limit;
                let page = &found[..found.len().min(limit)];
                let mut xml = format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult><Name>{bucket}</Name><Prefix>{}</Prefix><KeyCount>{}</KeyCount><MaxKeys>{limit}</MaxKeys><IsTruncated>{truncated}</IsTruncated>",
                    escape(&prefix),
                    page.len()
                );

                if truncated {
                    xml += &format!(
                        "<NextContinuationToken>{}</NextContinuationToken>",
                        escape(&page.last().unwrap().0)
                    );
                }

                for (key, size) in page {
                    xml += &format!(
                        "<Contents><Key>{}</Key><LastModified>2026-01-01T00:00:00.000Z</LastModified><ETag>\"etag\"</ETag><Size>{size}</Size><StorageClass>STANDARD</StorageClass></Contents>",
                        escape(key)
                    );
                }

                xml += "</ListBucketResult>";
                (200, vec![], xml.into_bytes())
            }
            ("POST", true) if has("delete") => {
                let body = String::from_utf8_lossy(&request.body).to_string();
                let mut xml =
                    String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><DeleteResult>");

                for part in body.split("<Key>").skip(1) {
                    let key = unescape(part.split("</Key>").next().unwrap());

                    state.objects.remove(&(bucket.clone(), key.clone()));
                    xml += &format!("<Deleted><Key>{}</Key></Deleted>", escape(&key));
                }

                xml += "</DeleteResult>";
                (200, vec![], xml.into_bytes())
            }
            ("HEAD" | "GET", false) => {
                let Some(object) = state.objects.get(&id) else {
                    return not_found();
                };
                let size = object.body.len() as u64;
                let mut headers: Vec<(String, String)> =
                    object.headers.clone().into_iter().collect();

                headers.push(("etag".into(), "\"etag\"".into()));
                headers.push((
                    "last-modified".into(),
                    "Thu, 01 Jan 2026 00:00:00 GMT".into(),
                ));

                let range = request
                    .headers
                    .get("range")
                    .and_then(|range| range.strip_prefix("bytes="))
                    .map(|range| {
                        let (start, end) = range.split_once('-').unwrap();
                        let start: u64 = start.parse().unwrap();
                        let end: u64 = match end {
                            "" => size.saturating_sub(1),
                            end => end.parse::<u64>().unwrap().min(size.saturating_sub(1)),
                        };

                        (start, end)
                    });

                let body = match range {
                    Some((start, _)) if start >= size => {
                        return (
                            416,
                            vec![],
                            b"<Error><Code>InvalidRange</Code></Error>".to_vec(),
                        );
                    }
                    Some((start, end)) => {
                        headers.push((
                            "content-range".into(),
                            format!("bytes {start}-{end}/{size}"),
                        ));
                        object.body[start as usize..=end as usize].to_vec()
                    }
                    None => object.body.clone(),
                };
                let status = if range.is_some() { 206 } else { 200 };

                if request.method == "HEAD" {
                    headers.push(("content-length".into(), body.len().to_string()));

                    return (status, headers, Vec::new());
                }

                (status, headers, body)
            }
            ("PUT", false) if has("acl") => (200, vec![], vec![]),
            ("PUT", false) if has("partNumber") => {
                let upload = request.query["uploadId"].clone();
                let part: u32 = request.query["partNumber"].parse().unwrap();

                state
                    .uploads
                    .get_mut(&upload)
                    .unwrap()
                    .1
                    .insert(part, request.body.clone());
                (
                    200,
                    vec![("etag".into(), format!("\"part-{part}\""))],
                    vec![],
                )
            }
            ("PUT", false) if request.headers.contains_key("x-amz-copy-source") => {
                let source = Url::decode_path(&request.headers["x-amz-copy-source"]);
                let (from_bucket, from_key) =
                    source.trim_start_matches('/').split_once('/').unwrap();
                let Some(object) = state
                    .objects
                    .get(&(from_bucket.to_string(), from_key.to_string()))
                    .cloned()
                else {
                    return not_found();
                };

                state.objects.insert(id, object);
                (
                    200,
                    vec![],
                    b"<CopyObjectResult><ETag>\"etag\"</ETag><LastModified>2026-01-01T00:00:00.000Z</LastModified></CopyObjectResult>".to_vec(),
                )
            }
            ("PUT", false) => {
                state.objects.insert(
                    id,
                    Object {
                        body: request.body.clone(),
                        headers: kept(&request.headers),
                    },
                );
                (200, vec![("etag".into(), "\"etag\"".into())], vec![])
            }
            ("POST", false) if has("uploads") => {
                let upload = format!("upload-{}", state.uploads.len() + 1);

                state
                    .uploads
                    .insert(upload.clone(), (kept(&request.headers), BTreeMap::new()));

                let xml = format!(
                    "<InitiateMultipartUploadResult><Bucket>{bucket}</Bucket><Key>{}</Key><UploadId>{upload}</UploadId></InitiateMultipartUploadResult>",
                    escape(&key)
                );

                (200, vec![], xml.into_bytes())
            }
            ("POST", false) if has("uploadId") => {
                let (headers, parts) = state.uploads.remove(&request.query["uploadId"]).unwrap();
                let body = parts.into_values().flatten().collect();

                state.objects.insert(id, Object { body, headers });

                let xml = format!(
                    "<CompleteMultipartUploadResult><Bucket>{bucket}</Bucket><Key>{}</Key><ETag>\"etag\"</ETag></CompleteMultipartUploadResult>",
                    escape(&key)
                );

                (200, vec![], xml.into_bytes())
            }
            ("DELETE", false) if has("uploadId") => {
                state.uploads.remove(&request.query["uploadId"]);
                (204, vec![], vec![])
            }
            ("DELETE", false) => {
                state.objects.remove(&id);
                (204, vec![], vec![])
            }
            _ => (
                400,
                vec![],
                b"<Error><Code>NotImplemented</Code></Error>".to_vec(),
            ),
        }
    }
}

fn not_found() -> (u16, Vec<(String, String)>, Vec<u8>) {
    (
        404,
        vec![],
        b"<Error><Code>NoSuchKey</Code></Error>".to_vec(),
    )
}

/// The headers of a file that S3 keeps and answers back.
fn kept(headers: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    headers
        .iter()
        .filter(|(name, _)| {
            name.starts_with("x-amz-meta-")
                || [
                    "content-type",
                    "content-disposition",
                    "content-encoding",
                    "cache-control",
                ]
                .contains(&name.as_str())
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

async fn read(socket: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0; 64 * 1024];
    let end = loop {
        let read = socket.read(&mut buffer).await.ok()?;

        if read == 0 {
            return None;
        }

        data.extend_from_slice(&buffer[..read]);

        if let Some(end) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
    };
    let head = String::from_utf8_lossy(&data[..end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let headers: BTreeMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let length: usize = headers
        .get("content-length")
        .map_or(0, |length| length.parse().unwrap());
    let mut body = data[end + 4..].to_vec();

    while body.len() < length {
        let read = socket.read(&mut buffer).await.ok()?;

        if read == 0 {
            break;
        }

        body.extend_from_slice(&buffer[..read]);
    }

    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let query = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((name, value)) => (Url::decode_path(name), Url::decode_path(value)),
            None => (Url::decode_path(pair), String::new()),
        })
        .collect();

    Some(Request {
        method,
        path: path.to_string(),
        query,
        headers,
        body,
    })
}

async fn send(socket: &mut TcpStream, status: u16, headers: &[(String, String)], body: &[u8]) {
    let mut head = format!("HTTP/1.1 {status} OK\r\nconnection: close\r\n");

    for (name, value) in headers {
        head += &format!("{name}: {value}\r\n");
    }

    if !headers.iter().any(|(name, _)| name == "content-length") {
        head += &format!("content-length: {}\r\n", body.len());
    }

    head += "\r\n";

    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body).await;
    let _ = socket.shutdown().await;
}
