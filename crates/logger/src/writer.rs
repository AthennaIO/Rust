//! The driver `file`: each file has a thread that writes its lines, in the order they
//! arrive, so a log never waits for the disk. When the queue is full, the line is lost and
//! counted, and the next line that fits says how many were lost.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use athenna_common::Path;

use crate::driver::report;
use crate::{Channel, Driver, Level, Message};

/// How many lines wait for the disk, for each file.
const QUEUE: usize = 10_000;

enum Job {
    Line(String),
    Flush(mpsc::Sender<()>),
}

/// The thread of one file.
struct Writer {
    sender: SyncSender<Job>,
    lost: AtomicU64,
}

static WRITERS: LazyLock<Mutex<HashMap<PathBuf, Arc<Writer>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn writer(path: PathBuf) -> Option<Arc<Writer>> {
    let mut writers = WRITERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    if let Some(writer) = writers.get(&path) {
        return Some(Arc::clone(writer));
    }

    let (sender, receiver) = mpsc::sync_channel(QUEUE);
    let thread_path = path.clone();
    let started = std::thread::Builder::new()
        .name("athenna-logger-file".into())
        .spawn(move || {
            crate::layer::inside_logger(|| write_lines(&thread_path, &receiver));
        });

    if started.is_err() {
        report("the thread that writes the logs in a file could not start");

        return None;
    }

    let writer = Arc::new(Writer {
        sender,
        lost: AtomicU64::new(0),
    });

    writers.insert(path, Arc::clone(&writer));

    Some(writer)
}

fn write_lines(path: &std::path::Path, receiver: &Receiver<Job>) {
    let mut file: Option<BufWriter<std::fs::File>> = None;
    let mut failed = false;

    loop {
        let job = match receiver.try_recv() {
            Ok(job) => job,
            Err(TryRecvError::Empty) => {
                if let Some(file) = &mut file {
                    let _ = file.flush();
                }

                match receiver.recv() {
                    Ok(job) => job,
                    Err(_) => return,
                }
            }
            Err(TryRecvError::Disconnected) => return,
        };

        match job {
            Job::Line(line) => {
                if file.is_none() {
                    file = open(path, &mut failed);
                }

                let written = file.as_mut().map(|file| {
                    file.write_all(line.as_bytes())
                        .and_then(|()| file.write_all(b"\n"))
                });

                match written {
                    Some(Ok(())) => failed = false,
                    Some(Err(error)) => {
                        if !failed {
                            report(&format!(
                                "the logs could not be written in {}: {}",
                                path.display(),
                                error.kind()
                            ));
                        }

                        failed = true;
                        file = None;
                    }
                    None => {}
                }
            }
            Job::Flush(done) => {
                if let Some(file) = &mut file {
                    let _ = file.flush();
                }

                let _ = done.send(());
            }
        }
    }
}

fn open(path: &std::path::Path, failed: &mut bool) -> Option<BufWriter<std::fs::File>> {
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }

    match OpenOptions::new().create(true).append(true).open(path) {
        Ok(file) => Some(BufWriter::new(file)),
        Err(error) => {
            if !*failed {
                report(&format!(
                    "the file {} could not be opened for the logs: {}",
                    path.display(),
                    error.kind()
                ));
            }

            *failed = true;

            None
        }
    }
}

/// Wait until every file has its lines, as before the application stops.
pub(crate) fn flush(wait: Duration) {
    let writers: Vec<Arc<Writer>> = WRITERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values()
        .cloned()
        .collect();

    for writer in writers {
        let (done, finished) = mpsc::channel();

        if writer.sender.send(Job::Flush(done)).is_ok() {
            let _ = finished.recv_timeout(wait);
        }
    }
}

/// The driver `file`.
pub(crate) struct File {
    channel: Channel,
    writer: Option<Arc<Writer>>,
}

impl File {
    pub(crate) fn new(channel: Channel) -> Self {
        let path = channel
            .file_path
            .as_ref()
            .map_or_else(|| Path::logs("athenna.log"), PathBuf::from);

        Self {
            writer: writer(path),
            channel,
        }
    }
}

impl Driver for File {
    fn transport(&self, message: &Message) {
        let Some(writer) = &self.writer else {
            return;
        };

        let lost = writer.lost.swap(0, Ordering::Relaxed);

        if lost > 0 {
            let notice = Message::new(
                Level::Warn,
                format!("{lost} logs were not written, because the queue of the file was full"),
            );
            let notice = self.channel.format(&notice, true);

            if writer.sender.try_send(Job::Line(notice)).is_err() {
                writer.lost.fetch_add(lost, Ordering::Relaxed);
            }
        }

        match writer
            .sender
            .try_send(Job::Line(self.channel.format(message, true)))
        {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                writer.lost.fetch_add(1, Ordering::Relaxed);
            }
            Err(TrySendError::Disconnected(_)) => {}
        }
    }
}
