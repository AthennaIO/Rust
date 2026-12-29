//! Tests of `Timeout`. The Node.js version has none.

use std::sync::atomic::{AtomicBool, Ordering};

use athenna_common::prelude::*;
use tokio::time::Instant;

#[derive(Debug, Error, Exception)]
#[error("the line is offline")]
#[exception(status = 503)]
struct Offline;

async fn answer_after(time: Duration) -> Result<&'static str, Offline> {
    sleep(time).await;

    Ok("answer")
}

async fn fail_after(time: Duration) -> Result<&'static str, Offline> {
    sleep(time).await;

    Err(Offline)
}

#[tokio::test(start_paused = true)]
async fn returns_the_answer_that_comes_in_time() {
    let start = Instant::now();
    let answer = Timeout::when(answer_after(1.seconds()))
        .after(5.seconds())
        .on_timeout(|| "timeout")
        .on_error(|_| "error")
        .race()
        .await;

    assert_eq!(answer.unwrap(), "answer");
    assert_eq!(start.elapsed(), 1.seconds());
}

#[tokio::test(start_paused = true)]
async fn uses_the_value_of_each_case() {
    let race = |work| {
        Timeout::when(work)
            .after(5.seconds())
            .on_timeout(|| "timeout")
            .on_error(|_| "error")
            .race()
    };

    assert_eq!(race(fail_after(6.seconds())).await.unwrap(), "timeout");
    assert_eq!(race(fail_after(4.seconds())).await.unwrap(), "error");
}

#[tokio::test(start_paused = true)]
async fn without_a_value_the_error_has_the_line_of_the_call() {
    let slow = Timeout::when(answer_after(1.hours())).after(5.seconds());
    let (line, error) = (line!(), slow.race().await.unwrap_err());

    assert_eq!((error.status, error.code.as_str()), (504, "E_TIMEOUT"));
    assert_eq!(error.message, "it did not finish in 5s");
    assert_eq!(
        (error.location.file(), error.location.line()),
        (file!(), line)
    );

    let failed = Timeout::when(fail_after(1.seconds())).after(5.seconds());
    let (line, error) = (line!(), failed.race().await.unwrap_err());

    assert_eq!((error.status, error.code.as_str()), (503, "E_OFFLINE"));
    assert!(error.original::<Offline>().is_some());
    assert_eq!(
        (error.location.file(), error.location.line()),
        (file!(), line)
    );
}

#[tokio::test]
async fn an_exception_keeps_its_own_line() {
    let (line, exception) = (line!(), Exception::new("no connection"));
    let work = async move { Err::<(), _>(exception) };
    let error = Timeout::when(work)
        .after(5.seconds())
        .race()
        .await
        .unwrap_err();

    assert_eq!(error.location.line(), line);
}

#[tokio::test(start_paused = true)]
async fn cancels_the_work() {
    let finished = AtomicBool::new(false);
    let work = async {
        sleep(10.seconds()).await;
        finished.store(true, Ordering::Relaxed);

        Ok::<_, Exception>(())
    };

    assert!(Timeout::when(work).after(5.seconds()).race().await.is_err());

    sleep(1.minutes()).await;

    assert!(!finished.into_inner());
}
