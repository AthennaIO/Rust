//! What a request receives.

use std::fmt::{self, Debug};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use indexmap::IndexMap;
use serde::de::DeserializeOwned;
use serde::{Serialize, Serializer};
use tokio::io::{AsyncRead, ReadBuf};

use crate::error::CommonError;

/// The answer of a server, with its whole body. See [`HttpClient`](crate::HttpClient).
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_common::HttpClient;
/// # #[derive(serde::Deserialize)]
/// # struct User { name: String }
/// # async fn run() -> Result<(), CommonError> {
/// let response = HttpClient::get("https://api.example.com/users/1").await?;
///
/// if response.ok {
///     let user: User = response.json()?;
/// }
/// # Ok(())
/// # }
/// # use athenna_common::CommonError;
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct ClientResponse {
    /// The status of the answer, such as `200`.
    pub status_code: u16,
    /// If the status is from 200 to 299, or 304. Without following redirects, a status
    /// from 300 to 399 is also `ok`.
    pub ok: bool,
    /// The headers, with their names in lowercase. A header that comes more than once
    /// has its values joined by `, `.
    pub headers: IndexMap<String, String>,
    /// The URL that answered, after the redirects.
    pub url: String,
    /// The URL of the request, before the redirects.
    pub request_url: String,
    /// The URLs of each redirect, in order.
    pub redirect_urls: Vec<String>,
    /// How many times the request was tried again.
    pub retry_count: u32,
    /// How long the request took.
    pub timings: Timings,
    pub(crate) body: Vec<u8>,
}

impl ClientResponse {
    /// Read the body as JSON, in any type that serde reads.
    ///
    /// # Errors
    ///
    /// [`CommonError::InvalidData`] when the body is not JSON of that type.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let user: Value = HttpClient::get("https://api.example.com/users/1").await?.json()?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, CommonError> {
        serde_json::from_slice(&self.body).map_err(|error| CommonError::InvalidData {
            format: "JSON",
            reason: error.to_string(),
        })
    }

    /// Read the body as a text. Bytes that are not valid UTF-8 become `�`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let page = HttpClient::get("https://example.com").await?.text();
    /// # Ok(())
    /// # }
    /// ```
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The bytes of the body, as an image.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::get("https://example.com/logo.png").await?;
    /// let size = response.bytes().len();
    /// # Ok(())
    /// # }
    /// ```
    pub fn bytes(&self) -> &[u8] {
        &self.body
    }

    /// Take the bytes of the body, without copying them.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let logo: Vec<u8> = HttpClient::get("https://example.com/logo.png").await?.into_bytes();
    /// # Ok(())
    /// # }
    /// ```
    pub fn into_bytes(self) -> Vec<u8> {
        self.body
    }

    /// A header, with its name in any case.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let response = HttpClient::get("https://example.com").await?;
    /// let kind = response.header("Content-Type");
    /// # Ok(())
    /// # }
    /// ```
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// The body is written by its size, so a log never receives a whole file, and the URL
/// without its query and its password, which may have secrets.
impl Debug for ClientResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientResponse")
            .field("status_code", &self.status_code)
            .field("url", &super::send::safe_url(&self.url))
            .field("body", &format_args!("{} bytes", self.body.len()))
            .finish_non_exhaustive()
    }
}

/// How long a request took. They are written in milliseconds in JSON.
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::{CommonError, HttpClient};
/// # async fn run() -> Result<(), CommonError> {
/// let response = HttpClient::get("https://example.com").await?;
///
/// println!("it took {:?}", response.timings.total);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Timings {
    /// Until the status and the headers arrived.
    #[serde(serialize_with = "milliseconds")]
    pub first_byte: Duration,
    /// To receive the body, after the headers.
    #[serde(serialize_with = "milliseconds")]
    pub download: Duration,
    /// The whole request.
    #[serde(serialize_with = "milliseconds")]
    pub total: Duration,
}

fn milliseconds<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u64(u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
}

/// The answer of a server, with a body that is read as it arrives. Read it as a file,
/// with the methods of [`AsyncReadExt`](tokio::io::AsyncReadExt), or copy it with
/// [`tokio::io::copy`]. See [`HttpClientBuilder::stream`](crate::HttpClientBuilder::stream).
///
/// # Examples
///
/// ```no_run
/// # use athenna_common::prelude::*;
/// # use athenna_common::{CommonError, HttpClient};
/// # async fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
/// let mut stream = HttpClient::builder().url("https://example.com/video.mp4").stream().await?;
/// let mut file = tokio::fs::File::create("video.mp4").await?;
///
/// tokio::io::copy(&mut stream, &mut file).await?;
/// # Ok(())
/// # }
/// ```
pub struct ClientStream {
    /// The status of the answer, such as `200`.
    pub status_code: u16,
    /// If the status is from 200 to 299, or 304.
    pub ok: bool,
    /// The headers, with their names in lowercase.
    pub headers: IndexMap<String, String>,
    /// The URL that answered, after the redirects.
    pub url: String,
    /// The URL of the request, before the redirects.
    pub request_url: String,
    /// The URLs of each redirect, in order.
    pub redirect_urls: Vec<String>,
    pub(crate) body: Pin<Box<dyn AsyncRead + Send>>,
    /// The piece that the stream reads now.
    pub(crate) piece: BytesMut,
}

impl ClientStream {
    /// A header, with its name in any case.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::{CommonError, HttpClient};
    /// # async fn run() -> Result<(), CommonError> {
    /// let stream = HttpClient::builder().url("https://example.com/video.mp4").stream().await?;
    /// let kind = stream.header("content-type");
    /// # Ok(())
    /// # }
    /// ```
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

impl AsyncRead for ClientStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.body.as_mut().poll_read(context, buffer)
    }
}

/// The body in pieces, as they arrive, so it may go on to another place without a copy
/// in memory, as the answer of a route.
impl futures_util::Stream for ClientStream {
    type Item = std::io::Result<Bytes>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();

        if this.piece.capacity() == 0 {
            this.piece.reserve(PIECE);
        }

        match tokio_util::io::poll_read_buf(this.body.as_mut(), context, &mut this.piece) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(0)) => Poll::Ready(None),
            Poll::Ready(Ok(_)) => Poll::Ready(Some(Ok(this.piece.split().freeze()))),
            Poll::Ready(Err(error)) => Poll::Ready(Some(Err(error))),
        }
    }
}

/// The most bytes of a piece of a stream.
const PIECE: usize = 8 * 1024;

impl Debug for ClientStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientStream")
            .field("status_code", &self.status_code)
            .field("url", &super::send::safe_url(&self.url))
            .finish_non_exhaustive()
    }
}
