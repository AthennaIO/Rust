//! The tags of the application and the components written as tags, against the output of
//! Edge in `oracle-tags.json` and `oracle-supercharged.json`.

use std::future::IntoFuture;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use athenna_common::{Exception, Result};
use athenna_config::Config;
use athenna_view::prelude::*;
use serde_json::{Value as Json, json};

/// The text of a render with `.await` that needs no runtime, as one without async tags.
#[allow(clippy::unwrap_used)]
fn futures_ready(render: Render) -> Result<String, ViewError> {
    let mut future = render.into_future();
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());

    match std::pin::Pin::new(&mut future).poll(&mut context) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => unreachable!("the render waited"),
    }
}

/// A folder of the test, empty.
#[allow(clippy::unwrap_used)]
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("athenna-view-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);

    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[allow(clippy::unwrap_used)]
fn write(path: PathBuf, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A block tag that writes its children a number of times.
struct Children(usize);

impl Tag for Children {
    fn block(&self) -> bool {
        true
    }

    fn render(&self, tag: &mut TagCall) -> Result<()> {
        let children = tag.children()?;

        tag.write_raw(&children.repeat(self.0));

        Ok(())
    }
}

/// A tag that writes a text.
struct Fixed {
    text: &'static str,
    block: bool,
    seekable: bool,
    no_new_line: bool,
}

impl Fixed {
    fn new(text: &'static str) -> Fixed {
        Fixed {
            text,
            block: false,
            seekable: true,
            no_new_line: false,
        }
    }
}

impl Tag for Fixed {
    fn block(&self) -> bool {
        self.block
    }

    fn seekable(&self) -> bool {
        self.seekable
    }

    fn no_new_line(&self) -> bool {
        self.no_new_line
    }

    fn render(&self, tag: &mut TagCall) -> Result<()> {
        tag.write_raw(self.text);

        Ok(())
    }
}

/// Check a render against the output or the error of Edge, with the line and the column.
fn assert_as_edge(name: &str, result: Result<String, ViewError>, case: &Json) {
    match (result, case["output"].as_str()) {
        (Ok(output), Some(edge)) => assert_eq!(output, edge, "{name}"),
        (
            Err(ViewError::Template {
                message,
                line,
                column,
                ..
            }),
            None,
        ) => {
            assert_eq!(Some(message.as_str()), case["error"].as_str(), "{name}");
            assert_eq!(Some(line as u64), case["line"].as_u64(), "{name}");
            assert_eq!(Some(column as u64), case["col"].as_u64(), "{name}");
        }
        (result, _) => unreachable!("{name}: {result:?}, and Edge gives {case}"),
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn renders_the_tags_of_the_application_as_edge() {
    let cases: Vec<Json> = serde_json::from_str(include_str!("oracle-tags.json")).unwrap();

    View::add_tag("shout", Children(1));
    View::add_tag("twice", Children(2));
    View::add_tag(
        "mark",
        Fixed {
            no_new_line: true,
            ..Fixed::new("*")
        },
    );
    View::add_tag(
        "hidden",
        Fixed {
            no_new_line: true,
            ..Fixed::new("")
        },
    );
    View::add_tag(
        "line",
        Fixed {
            seekable: false,
            ..Fixed::new("<hr>")
        },
    );
    View::add_tag("year", Fixed::new("2026"));

    for case in &cases {
        let template = case["template"].as_str().unwrap();

        assert_as_edge(template, View::render_raw(template, ()).sync(), case);
    }

    assert_eq!(cases.len(), 19);
}

#[test]
#[allow(clippy::unwrap_used)]
fn renders_components_written_as_tags_as_edge() {
    let worlds: Vec<Json> = serde_json::from_str(include_str!("oracle-supercharged.json")).unwrap();
    let mut checked = 0;

    for (index, world) in worlds.iter().enumerate() {
        let root = folder(&format!("supercharged-{index}"));

        for (path, text) in world["files"].as_object().unwrap() {
            write(root.join(path), text.as_str().unwrap());
        }

        View::create_view_disk("default", root.join("default"));
        View::create_view_disk("admin", root.join("admin"));

        for case in world["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let templates = case["templates"].as_object().unwrap();
            let tags = case["tags"].as_array().unwrap();

            for (template, text) in templates {
                View::create_template(template, text.as_str().unwrap());
            }

            for tag in tags {
                let text: &'static str = tag[2].as_str().unwrap().to_string().leak();

                View::add_tag(
                    tag[0].as_str().unwrap(),
                    Fixed {
                        block: tag[1].as_bool().unwrap(),
                        ..Fixed::new(text)
                    },
                );
            }

            let template = case["template"].as_str().unwrap();
            let result = futures_ready(View::render_raw(template, ()));

            assert_as_edge(name, result, case);

            for template in templates.keys() {
                View::remove_template(template);
            }

            // `@if` is removed too, as Node.js does: its case is the last one.
            for tag in tags {
                View::remove_tag(tag[0].as_str().unwrap());
            }

            checked += 1;
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    assert_eq!(checked, 44);
}

#[test]
fn adds_and_removes_tags_as_node() {
    View::add_tag("reverse", Fixed::new("Hello from reverse tag"));

    assert_eq!(
        View::render_raw("@reverse()", ()).sync().ok().as_deref(),
        Some("Hello from reverse tag")
    );

    View::remove_tag("reverse");
    View::remove_tag("not-found");

    assert_eq!(
        View::render_raw("@reverse()", ()).sync().ok().as_deref(),
        Some("@reverse()")
    );

    // A tag of Edge goes too.
    View::remove_tag("if");

    assert_eq!(
        View::render_raw("@if(true)\nyes\n@end", ())
            .sync()
            .ok()
            .as_deref(),
        Some("@if(true)\nyes\n@end")
    );
}

#[test]
#[allow(clippy::unwrap_used)]
fn reads_a_template_again_when_the_tags_change() {
    View::create_template("page", "A\n@!banner()\nB");

    assert_eq!(View::render("page", ()).sync().unwrap(), "A\n@!banner()\nB");

    // The template read before knows the new component. As Edge, the line break before a
    // tag is not written.
    View::create_template("banner", "BANNER");

    assert_eq!(View::render("page", ()).sync().unwrap(), "ABANNER\nB");

    View::remove_template("banner");

    assert_eq!(View::render("page", ()).sync().unwrap(), "A\n@!banner()\nB");

    // And a tag that was removed.
    View::create_template("reversed", "@reverse()");
    View::add_tag("reverse", Fixed::new("esrever"));

    assert_eq!(View::render("reversed", ()).sync().unwrap(), "esrever");

    View::remove_tag("reverse");

    assert_eq!(View::render("reversed", ()).sync().unwrap(), "@reverse()");
}

#[test]
#[allow(clippy::unwrap_used)]
fn finds_a_component_added_to_a_disk_out_of_production() {
    let root = folder("development");

    Config::set("app.environment", "development").unwrap();
    write(root.join("page.edge"), "@!alert()");
    View::create_view_disk("default", &root);

    assert_eq!(View::render("page", ()).sync().unwrap(), "@!alert()");

    write(root.join("components/alert.edge"), "ALERT");

    assert_eq!(View::render("page", ()).sync().unwrap(), "ALERT");

    std::fs::remove_file(root.join("components/alert.edge")).unwrap();

    assert_eq!(View::render("page", ()).sync().unwrap(), "@!alert()");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(clippy::unwrap_used)]
fn lists_the_components_of_a_disk_once_in_production() {
    let root = folder("production");

    Config::set("app.environment", "production").unwrap();
    write(root.join("page.edge"), "@!alert()");
    View::create_view_disk("default", &root);

    assert_eq!(View::render("page", ()).sync().unwrap(), "@!alert()");

    write(root.join("components/alert.edge"), "ALERT");

    assert_eq!(View::render("page", ()).sync().unwrap(), "@!alert()");

    // A disk mounted again is listed again.
    View::remove_view_disk("default");
    View::create_view_disk("default", &root);

    assert_eq!(View::render("page", ()).sync().unwrap(), "ALERT");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(clippy::unwrap_used)]
fn gives_the_errors_of_a_tag_and_of_its_children_where_they_are() {
    struct Stars;

    impl Tag for Stars {
        fn render(&self, tag: &mut TagCall) -> Result<()> {
            let count: usize = tag.argument(0)?;

            if count > 5 {
                return Err(Exception::new("A rating has up to 5 stars"));
            }

            tag.write(&"*".repeat(count));

            Ok(())
        }
    }

    View::add_tag("stars", Stars);
    View::add_tag("shout", Children(1));
    View::create_template("broken", "ok\n{{ user.name }}");

    let error = |template: &str| match View::render_raw(template, ()).sync() {
        Err(ViewError::Template {
            message,
            filename,
            line,
            column,
        }) => (message, filename, line, column),
        other => unreachable!("{template}: {other:?}"),
    };

    assert_eq!(
        error("a\n@stars(9)"),
        (
            "A rating has up to 5 stars".into(),
            "eval.edge".into(),
            2,
            7
        )
    );
    // The message never has the value of the argument.
    assert_eq!(
        error("@stars('secret')").0,
        "The argument 1 of @stars() is not valid"
    );
    assert_eq!(
        error("@shout()\nok\n  {{ user.name }}\n@end"),
        (
            "Cannot read properties of undefined (reading 'name')".into(),
            "eval.edge".into(),
            3,
            4
        )
    );
    assert_eq!(
        error("@shout()\n@include('broken')\n@end"),
        (
            "Cannot read properties of undefined (reading 'name')".into(),
            "broken".into(),
            2,
            2
        )
    );
    assert_eq!(View::render_raw("@stars(3)", ()).sync().unwrap(), "***");
}

/// An async tag that waits for a sleep before it writes its children.
struct Slow;

impl AsyncTag for Slow {
    fn block(&self) -> bool {
        true
    }

    async fn render(&self, tag: &mut TagCall) -> Result<()> {
        let millis: u64 = tag.argument(0)?;

        tokio::time::sleep(Duration::from_millis(millis)).await;

        let children = tag.children()?;

        tag.write_raw(&format!("[{}]", children.trim()));

        Ok(())
    }
}

#[tokio::test]
#[allow(clippy::unwrap_used)]
async fn waits_for_async_tags() {
    View::add_tag("slow", Slow);
    View::add_function("double", async |number: i64| number * 2);

    assert_eq!(
        View::render_raw("@slow(5)\nok\n@end", ()).await.unwrap(),
        "[ok]"
    );
    // Its children wait for an async function, and for another async tag.
    assert_eq!(
        View::render_raw(
            "@slow(1)\n{{ await double(21) }}\n@slow(1)\n{{ await double(2) }}\n@end\n@end",
            ()
        )
        .await
        .unwrap(),
        "[42[4]]"
    );

    let error = View::render_raw("@slow(1)\nok\n@end", ())
        .sync()
        .unwrap_err();

    assert!(
        error
            .to_string()
            .starts_with("The tag @slow() is async: render the view with .await"),
        "{error}"
    );
}

#[test]
#[allow(clippy::unwrap_used)]
fn waits_for_async_tags_on_every_kind_of_runtime() {
    View::add_tag("slow", Slow);

    let current = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();

    assert_eq!(
        current
            .block_on(View::render_raw("@slow(2)\nok\n@end", ()).into_future())
            .unwrap(),
        "[ok]"
    );

    // Without a runtime, it cannot wait.
    let error = futures_ready(View::render_raw("@slow(2)\nok\n@end", ())).unwrap_err();

    assert!(
        error
            .to_string()
            .starts_with("The tag @slow() is async: render the view inside a runtime of Tokio"),
        "{error}"
    );
}

/// An async tag that never ends, and tells when it was dropped.
struct Hanging(Arc<AtomicBool>);

struct Dropped(Arc<AtomicBool>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl AsyncTag for Hanging {
    async fn render(&self, _tag: &mut TagCall) -> Result<()> {
        let _dropped = Dropped(self.0.clone());

        std::future::pending::<()>().await;

        Ok(())
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn gives_the_thread_back_when_nobody_waits_for_an_async_tag() {
    let dropped = Arc::new(AtomicBool::new(false));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_time()
        .build()
        .unwrap();

    View::add_tag("hanging", Hanging(dropped.clone()));

    runtime.block_on(async {
        let render = View::render_raw("@hanging()", ()).into_future();

        assert!(
            tokio::time::timeout(Duration::from_millis(50), render)
                .await
                .is_err()
        );
    });

    // The only blocking thread is free again: another render runs on it.
    View::add_tag("slow", Slow);

    let html = runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(5),
            View::render_raw("@slow(1)\nok\n@end", ()).into_future(),
        )
        .await
    });

    assert_eq!(html.unwrap().unwrap(), "[ok]");
    assert!(dropped.load(Ordering::SeqCst));
}

#[tokio::test]
#[should_panic(expected = "the tag failed")]
async fn a_tag_that_panics_panics_the_render() {
    struct Broken;

    impl AsyncTag for Broken {
        async fn render(&self, _tag: &mut TagCall) -> Result<()> {
            #[allow(clippy::panic)]
            {
                panic!("the tag failed");
            }
        }
    }

    View::add_tag("broken", Broken);

    let _ = View::render_raw("@broken()", ()).await;
}

#[test]
#[allow(clippy::unwrap_used)]
fn takes_arguments_as_the_types_asked() {
    struct Summary;

    impl Tag for Summary {
        fn render(&self, tag: &mut TagCall) -> Result<()> {
            let name: String = tag.argument(0)?;
            let tags: Vec<String> = tag.argument(1)?;
            let page: Option<u32> = tag.argument(2)?;
            let user: Json = tag.argument(3)?;

            tag.write(&format!("{name} {tags:?} {page:?} {user}"));

            Ok(())
        }
    }

    View::add_tag("summary", Summary);

    assert_eq!(
        View::render_raw(
            "@summary(user.name, ['a', 'b'], undefined, user)",
            json!({ "user": { "name": "Ana" } })
        )
        .sync()
        .unwrap(),
        "Ana [&quot;a&quot;, &quot;b&quot;] None {&quot;name&quot;:&quot;Ana&quot;}"
    );
}

/// An async function that never ends in time, and tells when it was dropped.
fn hanging_function() -> Arc<AtomicBool> {
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = dropped.clone();

    View::add_function("hang", async move || {
        let _dropped = Dropped(flag.clone());

        tokio::time::sleep(Duration::from_secs(60)).await;
        1
    });

    dropped
}

#[test]
#[allow(clippy::unwrap_used)]
fn gives_the_thread_back_when_nobody_waits_for_a_wait_inside_an_async_tag() {
    // The children of an async tag wait too: for an async function, and for another tag.
    for template in [
        "@slow(1)\n{{ await hang() }}\n@end",
        "@slow(1)\n@hanging()\n@end",
    ] {
        let function = hanging_function();
        let tag = Arc::new(AtomicBool::new(false));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(1)
            .enable_time()
            .build()
            .unwrap();

        View::add_tag("slow", Slow);
        View::add_tag("hanging", Hanging(tag.clone()));

        runtime.block_on(async {
            let render = View::render_raw(template, ()).into_future();

            assert!(
                tokio::time::timeout(Duration::from_millis(50), render)
                    .await
                    .is_err()
            );
        });

        // The only blocking thread is free again: another render runs on it.
        let html = runtime.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(5),
                View::render_raw("@slow(1)\nok\n@end", ()).into_future(),
            )
            .await
        });

        assert_eq!(html.unwrap().unwrap(), "[ok]", "{template}");
        assert!(
            function.load(Ordering::SeqCst) || tag.load(Ordering::SeqCst),
            "{template}"
        );
    }
}

#[test]
#[allow(clippy::unwrap_used)]
fn shuts_down_while_an_async_tag_waits() {
    for template in ["@hanging()", "@slow(1)\n{{ await hang() }}\n@end"] {
        let function = hanging_function();
        let tag = Arc::new(AtomicBool::new(false));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();

        View::add_tag("slow", Slow);
        View::add_tag("hanging", Hanging(tag.clone()));
        runtime.spawn(View::render_raw(template, ()).into_future());
        std::thread::sleep(Duration::from_millis(50));

        let start = std::time::Instant::now();

        // Dropping the runtime waits for its threads for blocking work.
        drop(runtime);

        assert!(start.elapsed() < Duration::from_secs(5), "{template}");
        assert!(
            function.load(Ordering::SeqCst) || tag.load(Ordering::SeqCst),
            "{template}"
        );
    }
}

#[test]
fn stops_an_async_tag_when_its_runtime_shut_down() {
    View::add_tag("slow", Slow);

    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        unreachable!("a runtime of Tokio")
    };
    let handle = runtime.handle().clone();

    drop(runtime);

    let _inside = handle.enter();
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let mut render = View::render_raw("@slow(1)\nok\n@end", ()).into_future();

    assert!(matches!(
        std::pin::Pin::new(&mut render).poll(&mut context),
        std::task::Poll::Ready(Err(ViewError::Stopped))
    ));
}
