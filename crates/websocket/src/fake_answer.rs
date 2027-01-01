//! What a fake service may answer.

use std::fmt::{self, Debug, Formatter};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use athenna_common::Exception;

use crate::{Message, Socket};

/// What a fake service does with its side of the connection.
type Service = Arc<dyn Fn(Socket) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// How a fake service answers: see [`WebSocketFake::with()`](crate::WebSocketFake::with).
///
/// # Examples
///
/// ```
/// use athenna_websocket::{FakeAnswer, IntoFakeAnswer};
///
/// let _: FakeAnswer = 401.into_fake_answer();
/// ```
#[derive(Clone)]
pub struct FakeAnswer(pub(crate) Answer);

#[derive(Clone)]
pub(crate) enum Answer {
    Refused(u16),
    Service(Service),
}

impl Debug for FakeAnswer {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Answer::Refused(status) => write!(formatter, "Refused({status})"),
            Answer::Service(_) => formatter.write_str("Service"),
        }
    }
}

/// What [`WebSocketFake::with()`](crate::WebSocketFake::with) accepts as an answer.
///
/// # Examples
///
/// ```
/// use athenna_websocket::IntoFakeAnswer;
///
/// let _ = ["ready", "done"].into_fake_answer();
/// ```
pub trait IntoFakeAnswer {
    /// The answer of the fake service.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_websocket::IntoFakeAnswer;
    ///
    /// let _ = 503.into_fake_answer();
    /// ```
    fn into_fake_answer(self) -> FakeAnswer;
}

impl IntoFakeAnswer for u16 {
    fn into_fake_answer(self) -> FakeAnswer {
        FakeAnswer(Answer::Refused(self))
    }
}

impl<T: Into<Message>, const N: usize> IntoFakeAnswer for [T; N] {
    fn into_fake_answer(self) -> FakeAnswer {
        Vec::from(self).into_fake_answer()
    }
}

impl<T: Into<Message>> IntoFakeAnswer for Vec<T> {
    /// Send the messages at once, and keep the connection open until the code closes it.
    fn into_fake_answer(self) -> FakeAnswer {
        let messages: Vec<Message> = self.into_iter().map(Into::into).collect();
        let service = move |mut socket: Socket| {
            let messages = messages.clone();

            async move {
                for message in messages {
                    socket.sender().give(message).await?;
                }

                while socket.receive().await?.is_some() {}

                Ok(())
            }
        };

        service.into_fake_answer()
    }
}

impl<F, Fut> IntoFakeAnswer for F
where
    F: Fn(Socket) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), Exception>> + Send + 'static,
{
    fn into_fake_answer(self) -> FakeAnswer {
        FakeAnswer(Answer::Service(Arc::new(move |socket| {
            let work = self(socket);

            Box::pin(async move {
                if let Err(error) = work.await {
                    tracing::error!("the fake WebSocket failed: {error:?}");
                }
            })
        })))
    }
}
