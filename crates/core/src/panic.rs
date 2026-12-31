//! A panic, written as a fatal log.

use std::backtrace::{Backtrace, BacktraceStatus};
use std::cell::Cell;
use std::panic::PanicHookInfo;
use std::sync::Once;

use athenna_logger::Log;

/// Write every panic to the channel `exception`, as `fatal`, once: with the place in the
/// code where it happened and, inside a request, its context. A panic of a task of the
/// runtime only ends that task, as a request: the server keeps running, and `http` answers
/// 500 without writing the error again.
pub(crate) fn install() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| {
        let default = std::panic::take_hook();

        athenna_logger::__private::set_panics_logged();

        std::panic::set_hook(Box::new(move |info| {
            thread_local! {
                static INSIDE: Cell<bool> = const { Cell::new(false) };
            }

            // A panic of the logger itself is written by Rust, as usual.
            if INSIDE.replace(true) {
                default(info);
                return;
            }

            let log = Log::channel_or_vanilla("exception");

            // One log for each line, so the formatter keeps the lines.
            for line in describe(info).split('\n') {
                log.fatal(line);
            }

            INSIDE.set(false);
        }));
    });
}

fn describe(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a value that is not a text".to_string());
    let thread = std::thread::current();
    let location = info
        .location()
        .map(|location| {
            format!(
                " at {}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            )
        })
        .unwrap_or_default();
    let mut text = format!(
        "The thread `{}` panicked{location}: {message}",
        thread.name().unwrap_or("unnamed")
    );
    let backtrace = Backtrace::capture();

    if backtrace.status() == BacktraceStatus::Captured {
        text.push('\n');
        text.push_str(&backtrace.to_string());
    }

    text
}
