//! The drivers `slack`, `discord` and `telegram`. A thread of the logger sends their logs,
//! one after the other, so a log never waits for the network, and a failed request is
//! written in `stderr` without its URL, which is the secret of the webhook.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::time::Duration;

use athenna_common::{CommonError, HttpClientBuilder, Secret};
use serde_json::{Value, json};

use crate::driver::report;
use crate::{Channel, Driver, Message};

/// How many logs wait for the network.
const QUEUE: usize = 1_000;
/// How long one request may take.
const TIMEOUT: Duration = Duration::from_secs(10);

enum Job {
    Post {
        driver: &'static str,
        url: Secret<String>,
        body: Value,
    },
    Flush(mpsc::Sender<()>),
}

struct Sender {
    sender: SyncSender<Job>,
    lost: AtomicU64,
}

static SENDER: LazyLock<Option<Sender>> = LazyLock::new(|| {
    let (sender, receiver) = mpsc::sync_channel(QUEUE);
    let started = std::thread::Builder::new()
        .name("athenna-logger-webhook".into())
        .spawn(move || crate::layer::inside_logger(|| send_all(&receiver)));

    match started {
        Ok(_) => Some(Sender {
            sender,
            lost: AtomicU64::new(0),
        }),
        Err(_) => {
            report("the thread that sends the logs to the webhooks could not start");

            None
        }
    }
});

fn send_all(receiver: &Receiver<Job>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .on_thread_start(crate::layer::mark_inside_logger)
        .build();
    let Ok(runtime) = runtime else {
        report("the runtime that sends the logs to the webhooks could not start");

        return;
    };

    for job in receiver {
        match job {
            Job::Post { driver, url, body } => runtime.block_on(post(driver, &url, body)),
            Job::Flush(done) => {
                let _ = done.send(());
            }
        }
    }
}

async fn post(driver: &str, url: &Secret<String>, body: Value) {
    let sent = HttpClientBuilder::new()
        .timeout(TIMEOUT)
        .retry(0)
        .body(body)
        .post(url.expose().as_str())
        .await;

    match sent {
        Ok(_) => {}
        Err(CommonError::HttpStatus { status, .. }) => {
            report(&format!(
                "the driver `{driver}` could not send a log: the status was {status}"
            ));
        }
        Err(CommonError::HttpRequest { code, .. }) => {
            report(&format!(
                "the driver `{driver}` could not send a log: {code}"
            ));
        }
        Err(_) => report(&format!("the driver `{driver}` could not send a log")),
    }
}

/// Wait until every log was sent, as before the application stops.
pub(crate) fn flush(wait: Duration) {
    let Some(sender) = SENDER.as_ref() else {
        return;
    };
    let (done, finished) = mpsc::channel();

    if sender.sender.send(Job::Flush(done)).is_ok() {
        let _ = finished.recv_timeout(wait);
    }
}

fn enqueue(driver: &'static str, url: Secret<String>, body: Value) {
    let Some(sender) = SENDER.as_ref() else {
        return;
    };

    let lost = sender.lost.swap(0, Ordering::Relaxed);

    if lost > 0 {
        report(&format!(
            "{lost} logs were not sent to the webhooks, because their queue was full"
        ));
    }

    if let Err(TrySendError::Full(_)) = sender.sender.try_send(Job::Post { driver, url, body }) {
        sender.lost.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Kind {
    #[cfg(feature = "slack")]
    Slack,
    #[cfg(feature = "discord")]
    Discord,
    #[cfg(feature = "telegram")]
    Telegram,
}

/// The driver `slack`, `discord` or `telegram`.
pub(crate) struct Webhook {
    kind: Kind,
    channel: Channel,
}

impl Webhook {
    #[cfg(feature = "slack")]
    pub(crate) fn slack(channel: Channel) -> Self {
        Self {
            kind: Kind::Slack,
            channel,
        }
    }

    #[cfg(feature = "discord")]
    pub(crate) fn discord(channel: Channel) -> Self {
        Self {
            kind: Kind::Discord,
            channel,
        }
    }

    #[cfg(feature = "telegram")]
    pub(crate) fn telegram(channel: Channel) -> Self {
        Self {
            kind: Kind::Telegram,
            channel,
        }
    }
}

impl Driver for Webhook {
    fn transport(&self, message: &Message) {
        let text = self.channel.format(message, true);

        match self.kind {
            #[cfg(feature = "slack")]
            Kind::Slack => {
                let Some(url) = self.channel.url.clone() else {
                    return;
                };
                let body = match message.value() {
                    Value::Object(fields) if fields.contains_key("blocks") => json!({
                        "text": fields.get("text").cloned().unwrap_or(Value::String(text)),
                        "blocks": fields.get("blocks"),
                    }),
                    _ => json!({ "text": text }),
                };

                enqueue("slack", url, body);
            }
            #[cfg(feature = "discord")]
            Kind::Discord => {
                let Some(url) = self.channel.url.clone() else {
                    return;
                };
                let mut body = json!({ "content": text });

                if let Some(username) = &self.channel.username {
                    body["username"] = Value::String(username.clone());
                }

                enqueue("discord", url, body);
            }
            #[cfg(feature = "telegram")]
            Kind::Telegram => {
                let (Some(token), Some(chat_id)) = (&self.channel.token, &self.channel.chat_id)
                else {
                    return;
                };
                let url = format!("https://api.telegram.org/bot{}/sendMessage", token.expose());
                let mut body = json!({ "chat_id": chat_id, "text": text });

                if let Some(mode) = &self.channel.parse_mode {
                    body["parse_mode"] = Value::String(mode.clone());
                }

                enqueue("telegram", Secret::new(url), body);
            }
        }
    }
}
