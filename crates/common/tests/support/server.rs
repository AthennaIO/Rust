//! A small HTTP server on 127.0.0.1, so the tests of `HttpClient` never use the
//! internet. Each request is answered by its path.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The server, with how many times each path was asked for.
#[derive(Clone)]
pub struct Server {
    pub url: String,
    pub port: u16,
    hits: Arc<Mutex<HashMap<String, u32>>>,
}

impl Server {
    #[cfg(test)]
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = Server {
            url: format!("http://127.0.0.1:{port}"),
            port,
            hits: Arc::default(),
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

    #[cfg(test)]
    pub fn hits(&self, path: &str) -> u32 {
        self.hits
            .lock()
            .unwrap()
            .get(path)
            .copied()
            .unwrap_or_default()
    }

    #[cfg(test)]
    async fn answer(&self, mut socket: TcpStream) {
        let Some(request) = read(&mut socket).await else {
            return;
        };
        let path = request.path.split('?').next().unwrap().to_string();
        let hit = {
            let mut hits = self.hits.lock().unwrap();
            let hit = hits.entry(path.clone()).or_default();

            *hit += 1;
            *hit
        };
        let query = |name: &str| {
            request.path.split_once('?').and_then(|(_, query)| {
                query
                    .split('&')
                    .find_map(|pair| pair.strip_prefix(&format!("{name}=")).map(String::from))
            })
        };
        let echo = json!({
            "method": request.method,
            "path": request.path,
            "headers": request.headers,
            "body": String::from_utf8_lossy(&request.body),
        });
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();

        match parts.as_slice() {
            ["echo"] => send(&mut socket, 200, &[], echo.to_string().as_bytes()).await,
            ["status", code] => {
                let status = code.parse().unwrap();
                let mut headers = vec![];
                let retry_after = query("retry_after");

                if let Some(retry_after) = &retry_after {
                    headers.push(("retry-after", retry_after.as_str()));
                }

                send(&mut socket, status, &headers, echo.to_string().as_bytes()).await
            }
            ["flaky"] => {
                let status = if hit <= 2 { 503 } else { 200 };

                send(&mut socket, status, &[], format!("try {hit}").as_bytes()).await
            }
            ["redirect", code] => {
                let to = query("to").unwrap_or_else(|| "/echo".to_string());
                let to = to
                    .replace("%2F", "/")
                    .replace("%3A", ":")
                    .replace("%3F", "?")
                    .replace("%3D", "=");

                send(
                    &mut socket,
                    code.parse().unwrap(),
                    &[("location", &to)],
                    b"",
                )
                .await
            }
            ["loop"] => send(&mut socket, 302, &[("location", "/loop")], b"").await,
            ["slow"] => {
                let wait = query("ms").map_or(3000, |ms| ms.parse().unwrap());

                tokio::time::sleep(Duration::from_millis(wait)).await;
                send(&mut socket, 200, &[], b"late").await
            }
            ["stall"] => {
                let head =
                    "HTTP/1.1 200 OK\r\ncontent-length: 100\r\nconnection: close\r\n\r\nhalf";

                let _ = socket.write_all(head.as_bytes()).await;
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            ["cookie"] => {
                send(
                    &mut socket,
                    200,
                    &[("set-cookie", "session=abc; Path=/")],
                    b"",
                )
                .await
            }
            ["gzip"] => {
                // "zipped", compressed with gzip.
                let zipped = [
                    31, 139, 8, 0, 0, 0, 0, 0, 2, 19, 171, 202, 44, 40, 72, 77, 1, 0, 87, 104, 194,
                    226, 6, 0, 0, 0,
                ];

                send(&mut socket, 200, &[("content-encoding", "gzip")], &zipped).await
            }
            ["binary"] => send(&mut socket, 200, &[], &[0, 255, 254, 128]).await,
            ["empty"] => send(&mut socket, 200, &[], b"").await,
            ["broken"] => {
                let head =
                    "HTTP/1.1 200 OK\r\ncontent-length: 100\r\nconnection: close\r\n\r\nhalf";

                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
            ["file"] => {
                let content: Vec<u8> = (0..1000u32).map(|byte| (byte % 256) as u8).collect();

                send(
                    &mut socket,
                    200,
                    &[("content-type", "application/pdf")],
                    &content,
                )
                .await
            }
            _ => send(&mut socket, 404, &[], b"not found").await,
        }
    }
}

#[derive(Debug)]
struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

#[cfg(test)]
async fn read(socket: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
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
    let path = first.next()?.to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
        .collect();
    let size: usize = headers
        .get("content-length")
        .map_or(0, |size| size.parse().unwrap());
    let mut body = data[end + 4..].to_vec();

    while body.len() < size {
        let read = socket.read(&mut buffer).await.ok()?;

        if read == 0 {
            break;
        }

        body.extend_from_slice(&buffer[..read]);
    }

    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

#[cfg(test)]
async fn send(socket: &mut TcpStream, status: u16, headers: &[(&str, &str)], body: &[u8]) {
    let mut head = format!(
        "HTTP/1.1 {status} Status\r\ncontent-length: {}\r\nconnection: close\r\n",
        body.len()
    );

    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }

    head.push_str("\r\n");

    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body).await;
    let _ = socket.shutdown().await;
}

/// The JSON that `/echo` answers.
#[cfg(test)]
pub fn echo(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}
