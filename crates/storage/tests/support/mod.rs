//! What the tests of the storage share.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[cfg(feature = "s3")]
pub mod s3;

use std::path::PathBuf;

use athenna_config::Config;
use athenna_storage::DiskConfig;

/// A new folder of the scratch space, empty, for the files of one test.
pub fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir()
        .join("athenna-storage-tests")
        .join(format!("{name}-{}", std::process::id()));

    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::canonicalize(folder).unwrap()
}

/// Put a disk in the configuration.
pub fn disk(name: &str, config: DiskConfig) {
    Config::set(&format!("storage.disks.{name}"), config).unwrap();
}

/// A server on 127.0.0.1 that answers every request with the same answer, and its URL.
pub async fn serve(status: u16, content_type: &str, body: &[u8]) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let mut answer = format!(
        "HTTP/1.1 {status} OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();

    answer.extend_from_slice(body);

    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let answer = answer.clone();

            tokio::spawn(async move {
                let mut buffer = [0; 4096];
                let _ = socket.read(&mut buffer).await;
                let _ = socket.write_all(&answer).await;
                let _ = socket.shutdown().await;
            });
        }
    });

    url
}
