//! Hears the other servers, in a connection of its own.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use athenna_cache::redis::aio::PubSubStream;
use athenna_common::Result;
use futures_util::StreamExt;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use super::envelope::{Envelope, What};
use super::worker::{BEAT, Job};
use super::{Cluster, WAIT, report};
use crate::Message;
use crate::channels::connection::renew;
use crate::channels::member::Member;
use crate::channels::{hub, owner};

/// How many programs are remembered, to drop what one of them sends twice.
const MAX_SENDERS: usize = 10_000;

const AGAIN: Duration = Duration::from_millis(500);

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(3);

/// This server hears its own beats, so a longer silence is a connection that died.
const SILENCE: Duration = Duration::from_millis(BEAT.as_millis() as u64 * 5 / 2);

/// Start to listen, and wait until it does, for a while.
pub(super) async fn start(cluster: &Arc<Cluster>) {
    let (ready, wait) = oneshot::channel();

    tokio::spawn(run(Arc::downgrade(cluster), ready));
    // With Redis down, the connections open and talk inside this server.
    let _ = timeout(WAIT, wait).await;
    cluster.push(Job::Listening);
}

async fn run(cluster: Weak<Cluster>, ready: oneshot::Sender<()>) {
    let mut ready = Some(ready);
    let mut was_deaf = false;
    let mut heard = Heard::default();

    while let Some(cluster) = cluster.upgrade() {
        match connect(&cluster).await {
            Ok(stream) => {
                cluster.is_deaf.store(false, Ordering::Release);

                if let Some(ready) = ready.take() {
                    // Nobody may be waiting any more.
                    let _ = ready.send(());
                }

                if was_deaf {
                    heard.comes_back();
                    // The beat after it shows at once if something was lost.
                    cluster.push(Job::Reconcile);
                }

                hear(&cluster, stream, &mut heard).await;
                report("the connection was lost", "The channels do not hear Redis");
            }
            Err(error) if !was_deaf => report(error, "The channels do not hear Redis"),
            // It was already said, once.
            Err(_) => {}
        }

        was_deaf = true;
        cluster.is_deaf.store(true, Ordering::Release);
        drop(cluster);
        sleep(AGAIN).await;
    }
}

async fn connect(cluster: &Cluster) -> Result<PubSubStream> {
    let connecting = cluster.driver()?.listen(cluster.topic());

    Ok(timeout(CONNECTION_TIMEOUT, connecting)
        .await
        .map_err(|_| athenna_common::Exception::new("Redis did not answer in time."))??
        .into_on_message())
}

async fn hear(cluster: &Cluster, mut stream: PubSubStream, heard: &mut Heard) {
    while let Ok(Some(message)) = timeout(SILENCE, stream.next()).await {
        let Some((envelope, place)) = message
            .get_payload::<String>()
            .ok()
            .and_then(|payload| Envelope::open(&payload))
        else {
            continue;
        };

        if let Some(place) = place
            && heard.has_lost(place, matches!(envelope.what, What::Beat))
        {
            renew();
        }

        let is_own = envelope.from == cluster.id;

        match envelope.what {
            // A script sends these, so the server that asked hears them as the others do.
            What::Came {
                channel,
                member,
                socket_id,
            } => {
                if let Some(member) = Member::from_text(&member) {
                    hub::came(&channel, &member, place.unwrap_or_default(), &socket_id);
                }
            }
            What::Left { channel, user } => hub::left(&channel, &user, place.unwrap_or_default()),
            _ if is_own => {}
            what if heard.is_new(envelope.from, envelope.number) => apply(what),
            _ => {}
        }
    }
}

/// What this server heard, to know what it lost and what came twice.
#[derive(Default)]
struct Heard {
    /// The place of the last message. Redis gives one after the other, for every server.
    place: Option<u64>,
    /// The last number of each server.
    numbers: HashMap<String, u64>,
}

impl Heard {
    /// Without a place, this server never heard the others, and its browsers missed them all.
    fn comes_back(&self) {
        if self.place.is_none() {
            renew();
        }
    }

    /// Tell if a message is missing before this one. A beat takes no place, and has the last
    /// one. A smaller place is of a Redis that lost its memory, and maybe messages too.
    fn has_lost(&mut self, place: u64, is_beat: bool) -> bool {
        let last = self.place.replace(place);

        last.is_some_and(|last| last + u64::from(!is_beat) != place)
    }

    /// Tell if a message did not come before.
    fn is_new(&mut self, from: String, number: u64) -> bool {
        if number == 0 {
            return true;
        }

        // Each program that ever sent something stays here, so it is emptied at times.
        if self.numbers.len() >= MAX_SENDERS {
            self.numbers.clear();
        }

        let last = self.numbers.entry(from).or_default();
        let is_new = number > *last;

        *last = number.max(*last);
        is_new
    }
}

fn apply(what: What) {
    match what {
        What::Event {
            channel,
            text,
            except,
        } => hub::publish(&channel, &Message::from(text), except.as_deref()),
        What::Ended { code } => owner::close(&code),
        What::Moved { from, to } => owner::rename(&from, &to),
        What::Came { .. } | What::Left { .. } | What::Beat => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_message_is_not_new() {
        let mut heard = Heard::default();
        let mut is_new = |number| heard.is_new("a".into(), number);

        assert!(is_new(5));
        assert!(is_new(6));
        assert!(!is_new(6));
        assert!(!is_new(5));
        assert!(is_new(0));
        assert!(is_new(7));
        assert!(heard.is_new("b".into(), 1));
    }

    #[test]
    fn a_missing_place_is_a_lost_message() {
        let mut heard = Heard::default();

        assert!(!heard.has_lost(5, true));
        assert!(!heard.has_lost(6, false));
        assert!(!heard.has_lost(6, true));
        assert!(heard.has_lost(8, false));
        assert!(heard.has_lost(9, true));
        // Redis came back empty.
        assert!(heard.has_lost(1, false));
        assert!(!heard.has_lost(2, false));
    }
}
