//! The other servers of the application, which Redis connects. Without `websocket.store`
//! there is none, and nothing here runs.

mod envelope;
mod listener;
mod presence;
mod worker;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use athenna_cache::{Cache, RedisDriver, Store};
use athenna_common::{Exception, Result};
use athenna_config::Config;
use athenna_crypt::framework;
use tokio::sync::{OnceCell, mpsc, oneshot};

use self::worker::Job;
use super::hub::State;
use super::member::Member;
use super::owner::OwnerChange;
use crate::{Message, WebSocketConfig};

/// How long a caller waits for Redis. After it, the message goes on without the caller.
const WAIT: Duration = Duration::from_secs(1);

/// How many messages may wait for the task that talks with Redis.
const MAX_QUEUED: usize = 10_000;

static CURRENT: Mutex<Option<Arc<Cluster>>> = Mutex::new(None);

pub(crate) struct Cluster {
    /// The name of the store in the configuration.
    name: String,
    store: Store,
    /// The start of every key, of this application alone.
    base: String,
    /// This process.
    id: String,
    jobs: mpsc::UnboundedSender<Job>,
    queued: AtomicUsize,
    /// Redis does not answer, so nobody waits for it.
    is_down: AtomicBool,
    /// The connection that hears Redis is lost. Nothing is sent meanwhile: this server would
    /// not hear its own messages, and would take them for lost ones.
    is_deaf: AtomicBool,
    listening: OnceCell<()>,
}

/// The cluster of `websocket.store`, or `None` for one server, as with a store in memory.
pub(crate) fn current() -> Result<Option<Arc<Cluster>>> {
    let config = Config::get::<WebSocketConfig>();
    let Some(name) = config.store.as_deref().filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);

    // The task ends with its runtime, as between two tests.
    if let Some(cluster) = &*current
        && cluster.name == name
        && !cluster.jobs.is_closed()
    {
        return Ok(Some(Arc::clone(cluster)));
    }

    let store = Cache::store(name)?;

    if store.driver::<RedisDriver>().is_none() {
        return Ok(None);
    }

    let cluster = Cluster::start(name, store)?;

    *current = Some(Arc::clone(&cluster));
    Ok(Some(cluster))
}

impl Cluster {
    fn start(name: &str, store: Store) -> Result<Arc<Self>> {
        let (jobs, received) = mpsc::unbounded_channel();
        let mut id = [0; 8];

        framework::random(&mut id)?;

        // Redis gives a message to every database, so the name has to tell applications apart.
        let app = framework::sign("athenna:websocket:v1:application", b"")?;
        let base = format!("websocket:{}", app.get(..16).unwrap_or(&app));
        let base = store
            .driver::<RedisDriver>()
            .map_or_else(|| base.clone(), |driver| driver.key(&base));
        let cluster = Arc::new(Self {
            name: name.to_string(),
            store,
            base,
            id: format!("{:016x}", u64::from_le_bytes(id)),
            jobs,
            queued: AtomicUsize::new(0),
            is_down: AtomicBool::new(false),
            is_deaf: AtomicBool::new(false),
            listening: OnceCell::new(),
        });

        tokio::spawn(worker::run(Arc::downgrade(&cluster), received));
        Ok(cluster)
    }

    fn driver(&self) -> Result<&RedisDriver> {
        self.store
            .driver()
            .ok_or_else(|| Exception::new("The store of the channels is not of Redis."))
    }

    /// The channel of Redis that every server of the application hears.
    fn topic(&self) -> &str {
        &self.base
    }

    fn is_down(&self) -> bool {
        self.is_down.load(Ordering::Acquire)
    }

    fn push(&self, job: Job) {
        // It only fails while the process ends.
        let _ = self.jobs.send(job);
    }

    /// Hear the other servers. The first connection waits for it, so it misses nothing.
    pub(crate) async fn listen(self: &Arc<Self>) {
        self.listening
            .get_or_init(async || listener::start(self).await)
            .await;
    }

    /// Send a message to who is in the channel in the other servers.
    pub(crate) async fn publish(&self, channel: &str, message: &Message, except: Option<&str>) {
        let (done, wait) = oneshot::channel();

        if self.queue(channel, message, except, Some(done)) && !self.is_down() {
            // The worker keeps the message, whatever happens here.
            let _ = tokio::time::timeout(WAIT, wait).await;
        }
    }

    /// Send a whisper, which is worth nothing later: nobody waits for it nor keeps it.
    pub(crate) fn whisper(&self, channel: &str, message: &Message, except: Option<&str>) {
        self.queue(channel, message, except, None);
    }

    fn queue(
        &self,
        channel: &str,
        message: &Message,
        except: Option<&str>,
        done: Option<oneshot::Sender<()>>,
    ) -> bool {
        if self.queued.fetch_add(1, Ordering::AcqRel) >= MAX_QUEUED {
            self.queued.fetch_sub(1, Ordering::AcqRel);

            if done.is_some() {
                self.push(Job::Lost);
            }

            return false;
        }

        self.push(Job::Event {
            channel: channel.to_string(),
            text: message.text().unwrap_or_default().to_string(),
            except: except.map(ToString::to_string),
            done,
        });
        true
    }

    /// Tell the other servers whose connections to close or to follow, without waiting.
    pub(crate) fn owner(&self, change: OwnerChange) {
        self.push(Job::Owner { change, done: None });
    }

    /// Close the connections of a person in the other servers. An error is one that Redis did
    /// not receive yet: it still goes when Redis comes back.
    pub(crate) async fn disconnect(&self, code: String) -> Result<()> {
        let (done, wait) = oneshot::channel();

        self.push(Job::Owner {
            change: OwnerChange::Ended(code),
            done: Some(done),
        });

        match tokio::time::timeout(WAIT, wait).await {
            Ok(Ok(true)) => Ok(()),
            _ => Err(Exception::new(
                "Redis did not answer, so the other servers may still have connections of this \
                 person.",
            )
            .code("E_CHANNEL_DISCONNECT")
            .help("They close when Redis comes back, while this server is up.")),
        }
    }

    /// Put a member in a presence channel. The state has everyone, of every server.
    pub(crate) async fn enter(
        &self,
        channel: &str,
        socket_id: &str,
        member: &Member,
    ) -> Option<State> {
        let (done, wait) = oneshot::channel();

        self.push(Job::Enter {
            channel: channel.to_string(),
            socket_id: socket_id.to_string(),
            member: member.clone(),
            done: Some(done),
        });

        let state = match self.is_down() {
            true => None,
            false => tokio::time::timeout(WAIT, wait)
                .await
                .ok()
                .and_then(Result::ok)
                .flatten(),
        };

        if state.is_none() {
            // This browser will see only the people of this server until then.
            self.push(Job::Reconcile);
        }

        state
    }

    pub(crate) fn leave(&self, channel: &str, socket_id: &str, member: &Member) {
        self.push(Job::Leave {
            channel: channel.to_string(),
            socket_id: socket_id.to_string(),
            user: member.id().to_string(),
        });
    }

    /// Wait until what was queued is in Redis, as before the process ends.
    pub(crate) async fn flush(&self) {
        if self.is_down() {
            return;
        }

        let (done, wait) = oneshot::channel();

        self.push(Job::Flush(done));
        // Past the time, another server takes the members out.
        let _ = tokio::time::timeout(WAIT, wait).await;
    }

    pub(crate) async fn members(&self, channel: &str) -> Result<Vec<Member>> {
        presence::members(self, channel).await
    }
}

/// Write an error where the ones without a request go.
fn report(error: impl std::fmt::Display, what: &str) {
    athenna_http::__private::upgrade::log(
        &Exception::new(format!("{what}: {error}")).code("E_CHANNEL_REDIS"),
    );
}
