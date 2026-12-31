//! The program of `npx vite build --ssr`: one Node.js that stays running and renders. Each
//! line of its input is a request in JSON, and each line of its output is an answer, in any
//! order, with the id of the request.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::time::timeout;

use crate::ViteError;
use crate::config::{ViteSsr, full};
use crate::react::{Answer, Request};

/// How long to wait before trying again a program that did not start, so an application that
/// receives many requests does not start a Node.js for each one.
const PAUSE: Duration = Duration::from_secs(1);

/// How long the renders that already started have to end when the application stops. The
/// program waits as much for them.
const GOODBYE: Duration = Duration::from_secs(5);

static CURRENT: Mutex<State> = Mutex::const_new(State::Off);

enum State {
    Off,
    On(Program),
    Failed(Instant, ViteError),
}

/// The renders that wait for an answer.
#[derive(Default)]
struct Waiting {
    answers: HashMap<u64, oneshot::Sender<Answer>>,
    /// When the last answer arrived.
    answered: Option<Instant>,
}

#[derive(Clone)]
struct Program {
    /// The lines for its input. Closed when the program stops.
    lines: mpsc::Sender<String>,
    waiting: Arc<StdMutex<Waiting>>,
    /// Kills the program when something is sent.
    kill: mpsc::Sender<()>,
}

/// A line of the output.
#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    ready: bool,
    id: Option<u64>,
    #[serde(flatten)]
    answer: Answer,
}

pub(crate) async fn render(config: &ViteSsr, request: &Request<'_>) -> Result<String, ViteError> {
    static NEXT: AtomicU64 = AtomicU64::new(1);

    let program = running(config).await?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut line = json!(request);

    line["id"] = id.into();

    let (sender, answer) = oneshot::channel();
    let started = Instant::now();

    lock(&program.waiting).answers.insert(id, sender);

    // Dropping this future, as when the client leaves, also forgets the render.
    let _forget = Forget(&program, id);
    let sent = async {
        program
            .lines
            .send(format!("{line}\n"))
            .await
            .map_err(|_| ViteError::Stopped)?;
        answer.await.map_err(|_| ViteError::Stopped)
    };

    match timeout(config.timeout, sent).await {
        Ok(answer) => answer?.into_html(request.method),
        Err(_) => {
            // Nothing came back since then, so a component may hold the only thread of Node.js,
            // and every render would wait for it. While others are answered it stays.
            if lock(&program.waiting)
                .answered
                .is_none_or(|answered| answered < started)
            {
                program.kill.try_send(()).ok();
            }

            Err(ViteError::Timeout {
                method: request.method.into(),
            })
        }
    }
}

/// Let the renders end and stop the program, if it runs.
pub(crate) async fn stop() {
    let state = std::mem::replace(&mut *CURRENT.lock().await, State::Off);

    if let State::On(program) = state {
        let Program { lines, kill, .. } = program;

        // Without its input the program ends by itself.
        drop(lines);

        if timeout(GOODBYE + PAUSE, kill.closed()).await.is_err() {
            kill.try_send(()).ok();
        }
    }
}

struct Forget<'a>(&'a Program, u64);

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        lock(&self.0.waiting).answers.remove(&self.1);
    }
}

fn lock(waiting: &StdMutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The program, started when it is not running.
async fn running(config: &ViteSsr) -> Result<Program, ViteError> {
    let mut state = CURRENT.lock().await;

    match &*state {
        State::On(program) if !program.lines.is_closed() => return Ok(program.clone()),
        State::Failed(at, error) if at.elapsed() < PAUSE => return Err(error.clone()),
        _ => {}
    }

    match start(config).await {
        Ok(program) => {
            *state = State::On(program.clone());
            Ok(program)
        }
        Err(error) => {
            *state = State::Failed(Instant::now(), error.clone());
            Err(error)
        }
    }
}

async fn start(config: &ViteSsr) -> Result<Program, ViteError> {
    let failed = |reason: String| ViteError::Start { reason };
    let file = full(&config.file);

    if !file.is_file() {
        return Err(failed(format!("`{}` does not exist", file.display())));
    }

    // What the components log goes to the error output of the application.
    let mut child = Command::new(&config.node)
        .arg(&file)
        .env("NODE_ENV", "production")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| failed(format!("`{}`: {error}", config.node)))?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(failed("it has no input or output".into()));
    };
    let mut output = BufReader::new(output);

    match timeout(config.timeout, ready(&mut output)).await {
        Ok(true) => {}
        Ok(false) => {
            let status = child
                .wait()
                .await
                .map_err(|error| failed(error.to_string()))?;

            return Err(failed(format!("it stopped with {status}")));
        }
        Err(_) => return Err(failed("it took too long".into())),
    }

    let (lines, receiver) = mpsc::channel(64);
    let (kill, killed) = mpsc::channel(1);
    let waiting = Arc::new(StdMutex::new(Waiting::default()));

    tokio::spawn(run(child, input, output, receiver, killed, waiting.clone()));

    Ok(Program {
        lines,
        waiting,
        kill,
    })
}

async fn ready(output: &mut BufReader<ChildStdout>) -> bool {
    let mut line = String::new();

    matches!(output.read_line(&mut line).await, Ok(size) if size > 0)
        && serde_json::from_str::<Line>(&line).is_ok_and(|line| line.ready)
}

/// Keep the program until it stops. Writing and reading go on at the same time: a large
/// answer never waits for the next request.
async fn run(
    mut child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    lines: mpsc::Receiver<String>,
    mut killed: mpsc::Receiver<()>,
    waiting: Arc<StdMutex<Waiting>>,
) {
    tokio::select! {
        () = read(output, &waiting) => {}
        () = write(input, lines) => {}
        _ = killed.recv() => {}
    }

    child.kill().await.ok();

    // Every render that still waits receives `Stopped`.
    lock(&waiting).answers.clear();
}

async fn write(mut input: ChildStdin, mut lines: mpsc::Receiver<String>) {
    while let Some(line) = lines.recv().await {
        if input.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }

    // The application stops: close the input, and let the program answer what it has.
    drop(input);
    std::future::pending::<()>().await;
}

async fn read(mut output: BufReader<ChildStdout>, waiting: &StdMutex<Waiting>) {
    let mut line = String::new();

    while matches!(output.read_line(&mut line).await, Ok(size) if size > 0) {
        if let Ok(Line {
            id: Some(id),
            answer,
            ..
        }) = serde_json::from_str(&line)
        {
            let mut waiting = lock(waiting);

            waiting.answered = Some(Instant::now());

            if let Some(sender) = waiting.answers.remove(&id) {
                sender.send(answer).ok();
            }
        }

        line.clear();
    }
}
