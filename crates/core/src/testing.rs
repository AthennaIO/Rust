//! The applications of `#[athenna::test(http)]`.

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::pin::pin;
use std::task::Poll;

use athenna_common::Result;
use athenna_ioc::Application;

use crate::{boot, providers};

/// Start the applications without listening, run the test, and stop them, also when the
/// test fails. The test already read `.env.test`.
///
/// # Panics
///
/// When the application cannot start or stop, and with the panic of the test.
#[doc(hidden)]
#[allow(clippy::panic)]
pub async fn with_applications<F: Future<Output = ()>>(applications: &[Application], test: F) {
    if let Err(error) = start(applications).await {
        panic!("the application cannot start: {error}");
    }

    let mut test = pin!(test);
    // A panic of the test is kept until the providers shut down.
    let outcome = std::future::poll_fn(|context| {
        match catch_unwind(AssertUnwindSafe(|| test.as_mut().poll(context))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(())) => Poll::Ready(Ok(())),
            Err(panic) => Poll::Ready(Err(panic)),
        }
    })
    .await;
    let stopped = providers::stop(false).await;

    if let Err(panic) = outcome {
        resume_unwind(panic);
    }

    if let Err(error) = stopped {
        panic!("the application did not stop: {error}");
    }
}

async fn start(applications: &[Application]) -> Result<()> {
    crate::routes::register_console();
    boot::load(applications)?;
    providers::start(applications, false).await
}
