//! The only task that writes in Redis, so what happens in this server arrives in order.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use athenna_cache::redis::{Cmd, Pipeline, Value};
use athenna_common::{Exception, Result};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, interval, sleep_until, timeout};

use super::envelope::{Envelope, What};
use super::{Cluster, MAX_QUEUED, presence, report};
use crate::channels::hub::{self, State};
use crate::channels::member::Member;
use crate::channels::owner::OwnerChange;

/// How often a server says that it is up.
pub(super) const BEAT: Duration = Duration::from_secs(10);

/// How long a message waits for Redis to come back.
const KEPT_FOR: Duration = Duration::from_secs(60);

/// How much text may wait for Redis to come back.
const KEPT_BYTES: usize = 16 * 1024 * 1024;

const AGAIN: Duration = Duration::from_secs(1);

pub(super) const ANSWER_TIMEOUT: Duration = Duration::from_secs(2);

const BATCH: usize = 256;

pub(super) enum Job {
    /// Without `done` it is a whisper.
    Event {
        channel: String,
        text: String,
        except: Option<String>,
        done: Option<oneshot::Sender<()>>,
    },
    Owner {
        change: OwnerChange,
        done: Option<oneshot::Sender<bool>>,
    },
    Enter {
        channel: String,
        socket_id: String,
        member: Member,
        done: Option<oneshot::Sender<Option<State>>>,
    },
    Leave {
        channel: String,
        socket_id: String,
        user: String,
    },
    /// A message did not fit in the queue.
    Lost,
    /// This server has browsers from now on.
    Listening,
    /// The presence of this server may be wrong in Redis.
    Reconcile,
    Flush(oneshot::Sender<()>),
}

/// A command for Redis, and what to do with its end.
struct Step {
    job: Job,
    number: u64,
    size: usize,
    since: Instant,
}

struct Worker {
    cluster: Arc<Cluster>,
    steps: VecDeque<Step>,
    /// The bytes of the events in `steps`.
    size: usize,
    /// The last number given to a message.
    number: u64,
    /// How many messages the others will never hear.
    lost: u64,
    /// When to try again while it is down.
    next_try: Instant,
    is_listening: bool,
    /// It is time to say that this server is up.
    is_due: bool,
    /// A change of the presence did not arrive.
    is_wrong: bool,
}

pub(super) async fn run(cluster: Weak<Cluster>, mut jobs: mpsc::UnboundedReceiver<Job>) {
    let mut beat = interval(BEAT);
    let Some(cluster) = cluster.upgrade() else {
        return;
    };
    let mut worker = Worker {
        cluster,
        steps: VecDeque::new(),
        size: 0,
        number: 0,
        lost: 0,
        next_try: Instant::now(),
        is_listening: false,
        is_due: false,
        is_wrong: false,
    };

    loop {
        tokio::select! {
            job = jobs.recv() => match job {
                Some(job) => worker.add(job),
                None => return,
            },
            _ = beat.tick() => worker.is_due = true,
            () = sleep_until(worker.next_try), if worker.cluster.is_down() => {}
        }

        for _ in 0..BATCH {
            let Ok(job) = jobs.try_recv() else {
                break;
            };

            worker.add(job);
        }

        worker.work().await;
    }
}

impl Worker {
    fn add(&mut self, job: Job) {
        let mut size = 0;

        match &job {
            Job::Event { text, done, .. } => {
                self.cluster.queued.fetch_sub(1, Ordering::AcqRel);
                size = text.len();
                self.number += u64::from(done.is_some());
            }
            Job::Owner { .. } => self.number += 1,
            Job::Lost => {
                self.lost += 1;
                return;
            }
            Job::Listening => {
                self.is_listening = true;
                self.is_due = true;
                return;
            }
            Job::Reconcile => {
                self.is_wrong = true;
                return;
            }
            Job::Enter { .. } | Job::Leave { .. } | Job::Flush(_) => {}
        }

        self.size += size;
        self.steps.push_back(Step {
            number: match &job {
                Job::Event { done: None, .. } => 0,
                _ => self.number,
            },
            job,
            size,
            since: Instant::now(),
        });
    }

    async fn work(&mut self) {
        // While Redis is down, one try in each second is enough.
        if self.cluster.is_down() && Instant::now() < self.next_try {
            self.hold();
            return;
        }

        if self.cluster.is_deaf.load(Ordering::Acquire) {
            self.cluster.is_down.store(true, Ordering::Release);
            self.next_try = Instant::now() + AGAIN;
            self.hold();
            return;
        }

        while !self.steps.is_empty() || self.lost > 0 {
            if let Err(error) = self.send().await {
                self.failed(&error);
                return;
            }
        }

        if (self.is_due || self.cluster.is_down() || self.is_wrong)
            && let Err(error) = self.beat().await
        {
            self.failed(&error);
            return;
        }

        self.cluster.is_down.store(false, Ordering::Release);
    }

    /// Say that this server is up, and correct what Redis has wrong about the presence.
    async fn beat(&mut self) -> Result<()> {
        if !self.is_listening {
            return Ok(());
        }

        let was_forgotten = presence::beat(&self.cluster).await?;

        if self.is_wrong || was_forgotten {
            presence::reconcile(&self.cluster).await?;
            self.is_wrong = false;
        }

        self.is_due = false;

        Ok(())
    }

    /// Send the first steps in one round trip.
    async fn send(&mut self) -> Result<()> {
        let count = self.steps.len().min(BATCH);
        let mut pipeline = Pipeline::with_capacity(count + 1);

        if self.lost > 0 {
            // The others see the places that are missing, and their browsers start again.
            pipeline.add_command(presence::skip(&self.cluster, self.lost));
        }

        for step in self.steps.iter().take(count) {
            if let Some(command) = command(&self.cluster, step)? {
                pipeline.add_command(command);
            }
        }

        let answers: Vec<Value> = match pipeline.is_empty() {
            true => Vec::new(),
            false => {
                let mut connection = self.cluster.driver()?.client().await?;

                timeout(ANSWER_TIMEOUT, pipeline.query_async(&mut connection))
                    .await
                    .map_err(|_| Exception::new("Redis did not answer in time."))?
                    .map_err(|error| Exception::new(error.to_string()))?
            }
        };
        let mut answers = answers.into_iter();

        if self.lost > 0 {
            answers.next();
            self.lost = 0;
        }

        for step in self.steps.drain(..count) {
            self.size -= step.size;
            finish(step.job, &mut answers);
        }

        Ok(())
    }

    fn failed(&mut self, error: &Exception) {
        if !self.cluster.is_down() {
            self.cluster.is_down.store(true, Ordering::Release);
            report(error, "The channels do not reach the other servers");
        }

        self.next_try = Instant::now() + AGAIN;
        self.hold();
    }

    /// Keep what is still worth something later, and answer the others.
    fn hold(&mut self) {
        let mut kept = VecDeque::with_capacity(self.steps.len());

        for mut step in self.steps.drain(..) {
            if let Some(job) = held(step.job, &mut self.is_wrong) {
                step.job = job;
                kept.push_back(step);
            } else {
                self.size -= step.size;
            }
        }

        // The oldest events go first, and whose a connection is goes last.
        let is_event = |step: &Step| matches!(step.job, Job::Event { .. });
        let before = kept.len();
        let mut count = before;
        let mut size = self.size;

        kept.retain(|step| {
            let has_room = size <= KEPT_BYTES && count <= MAX_QUEUED;
            let stays = !is_event(step) || (step.since.elapsed() < KEPT_FOR && has_room);

            if !stays {
                count -= 1;
                size -= step.size;
            }

            stays
        });
        kept.drain(..count.saturating_sub(MAX_QUEUED));
        self.lost += (before - kept.len()) as u64;
        self.size = size;
        self.steps = kept;
    }
}

/// Tell who waits how it ended.
fn answer<T>(done: Option<oneshot::Sender<T>>, end: T) {
    if let Some(done) = done {
        // Who stopped waiting needs no answer.
        let _ = done.send(end);
    }
}

/// What stays of a job while Redis is down.
fn held(job: Job, is_wrong: &mut bool) -> Option<Job> {
    match job {
        Job::Event { done: None, .. } => None,
        Job::Event {
            channel,
            text,
            except,
            done: Some(done),
        } => {
            // A closed one keeps the event from being a whisper.
            let (kept, _) = oneshot::channel();
            answer(Some(done), ());

            Some(Job::Event {
                channel,
                text,
                except,
                done: Some(kept),
            })
        }
        Job::Owner { change, done } => {
            answer(done, false);

            Some(Job::Owner { change, done: None })
        }
        Job::Enter { done, .. } => {
            *is_wrong = true;

            answer(done, None);

            None
        }
        Job::Leave { channel, user, .. } => {
            *is_wrong = true;
            hub::left_alone(&channel, &user);
            None
        }
        Job::Flush(done) => {
            answer(Some(done), ());

            None
        }
        Job::Lost | Job::Listening | Job::Reconcile => None,
    }
}

fn command(cluster: &Cluster, step: &Step) -> Result<Option<Cmd>> {
    let what = match &step.job {
        Job::Event {
            channel,
            text,
            except,
            ..
        } => What::Event {
            channel: channel.clone(),
            text: text.clone(),
            except: except.clone(),
        },
        Job::Owner { change, .. } => match change.clone() {
            OwnerChange::Ended(code) => What::Ended { code },
            OwnerChange::Moved { from, to } => What::Moved { from, to },
        },
        Job::Enter {
            channel,
            socket_id,
            member,
            ..
        } => return presence::enter(cluster, channel, socket_id, member).map(Some),
        Job::Leave {
            channel,
            socket_id,
            user,
        } => {
            let place = presence::field(&cluster.id, socket_id);

            return presence::leave(cluster, channel, &place, user).map(Some);
        }
        Job::Lost | Job::Listening | Job::Reconcile | Job::Flush(_) => return Ok(None),
    };
    let message = Envelope {
        from: cluster.id.clone(),
        number: step.number,
        what,
    }
    .seal()?;

    if step.number > 0 {
        return Ok(Some(presence::publish(cluster, message)));
    }

    // A whisper that is lost harms nobody, so it takes no place.
    let mut command = Cmd::new();

    command.arg("PUBLISH").arg(cluster.topic()).arg(message);
    Ok(Some(command))
}

/// End a job. Each one that was a command took one answer.
fn finish(job: Job, answers: &mut impl Iterator<Item = Value>) {
    match job {
        Job::Event { done, .. } => {
            answers.next();

            answer(done, ());
        }
        Job::Owner { done, .. } => {
            answers.next();

            answer(done, true);
        }
        Job::Enter { done, .. } => {
            let state = answers.next().and_then(presence::state);

            answer(done, state);
        }
        Job::Leave { .. } => {
            answers.next();
        }
        Job::Flush(done) => {
            answer(Some(done), ());
        }
        Job::Lost | Job::Listening | Job::Reconcile => {}
    }
}
