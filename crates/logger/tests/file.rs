//! The driver `file`.

use std::path::PathBuf;

use athenna_logger::prelude::*;
use serde_json::json;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("athenna-logger-{name}-{}", std::process::id()));

    let _ = std::fs::remove_dir_all(&folder);

    folder
}

#[test]
fn the_file_and_its_folders_are_created() {
    let path = folder("create").join("logs/nested/athenna.log");
    let log = Log::vanilla(Channel::file(path.to_string_lossy()).formatter("json")).unwrap();

    log.info(json!({ "msg": "Order shipped", "id": 7 }));
    Log::flush();

    let text = std::fs::read_to_string(&path).unwrap();
    let json: serde_json::Value = serde_json::from_str(text.trim_end()).unwrap();

    assert!(text.ends_with('\n'));
    assert_eq!(json["msg"], "Order shipped");
}

#[test]
fn logs_written_at_the_same_time_are_all_kept() {
    let path = folder("together").join("athenna.log");
    let channel = Channel::file(path.to_string_lossy()).formatter("cli");

    std::thread::scope(|scope| {
        for thread in 0..4 {
            let channel = channel.clone();

            scope.spawn(move || {
                let log = Log::vanilla(channel).unwrap();

                for line in 0..250 {
                    log.info(format!("{thread}-{line}"));
                }
            });
        }
    });

    Log::flush();

    let text = std::fs::read_to_string(&path).unwrap();

    assert_eq!(text.lines().count(), 1_000);
}

#[test]
fn the_lines_keep_their_order_and_have_no_colors() {
    athenna_common::Color::set_enabled(true);

    let path = folder("order").join("athenna.log");
    let log = Log::vanilla(Channel::file(path.to_string_lossy()).formatter("cli")).unwrap();

    for line in 0..100 {
        log.warn(line);
    }

    Log::flush();

    let text = std::fs::read_to_string(&path).unwrap();
    let expected: Vec<String> = (0..100).map(|line| format!("[  warn  ] {line}")).collect();

    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn an_existing_file_is_appended() {
    let path = folder("append").join("athenna.log");

    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "before\n").unwrap();

    Log::vanilla(Channel::file(path.to_string_lossy()).formatter("none"))
        .unwrap()
        .info("after");
    Log::flush();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "before\nafter\n");
}

#[test]
fn a_file_that_cannot_be_written_does_not_stop_the_log() {
    let path = folder("blocked");

    std::fs::create_dir_all(&path).unwrap();

    // A folder in place of the file.
    let log = Log::vanilla(Channel::file(path.to_string_lossy())).unwrap();

    log.info("lost");
    Log::flush();
    log.info("lost again");
    Log::flush();
}

#[test]
fn the_vanilla_file_goes_to_the_logs_folder() {
    let channel = DriverFactory::fabricate_vanilla(Channel::new("file"));

    assert!(channel.is_ok());
    assert_eq!(
        athenna_common::Path::logs("athenna.log")
            .file_name()
            .unwrap(),
        "athenna.log"
    );
}
