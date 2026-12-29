//! The views: rendering templates of disks, of memory, of texts and of files, the
//! properties and functions every template sees, and the names that stay inside a disk.

use std::future::IntoFuture;
use std::path::PathBuf;

use athenna_config::Config;
use athenna_view::prelude::*;
use serde::Serialize;
use serde_json::json;

/// The disks of the tests: `tests/views`, and `admin` with its folder.
#[allow(clippy::unwrap_used)]
fn disks() {
    Config::set("view.disk", "tests/views").unwrap();
    Config::set("view.named_disks.admin", "tests/views/admin").unwrap();
}

fn users() -> serde_json::Value {
    json!({
        "users": [
            { "id": 1, "name": "Ana", "email": "ana@example.com" },
            { "id": 2, "name": "Lima", "email": "lima@example.com" },
        ]
    })
}

fn assert_lists_the_users(html: &str) {
    assert!(html.contains("<title>Hello World!</title>"));
    assert!(html.contains("&copy; Lima lima@example.com"));

    for (id, name, email) in [
        (1, "Ana", "ana@example.com"),
        (2, "Lima", "lima@example.com"),
    ] {
        assert!(html.contains(&format!("<li>{id}</li>")));
        assert!(html.contains(&format!("<li>{name}</li>")));
        assert!(html.contains(&format!("<li>{email}</li>")));
    }
}

fn copyright() -> serde_json::Value {
    json!({ "package": "view", "author": "Ana", "email": "ana@example.com" })
}

#[tokio::test]
async fn renders_the_templates_of_disks() {
    disks();

    assert_lists_the_users(&View::render("admin::list_users", users()).await.unwrap());
    assert_lists_the_users(&View::render("admin/list_users", users()).await.unwrap());
    assert_lists_the_users(
        &View::render("admin/list_users.edge", users())
            .sync()
            .unwrap(),
    );
}

#[tokio::test]
async fn renders_the_templates_created_in_memory() {
    View::create_template_by_path("copyright", "tests/views/components/copyright.edge").unwrap();

    let html = View::render("copyright", copyright()).await.unwrap();

    assert!(html.contains(" * @athenna/view"));
    assert!(html.contains(" * (c) Ana <ana@example.com>"));
    assert_eq!(View::render("copyright", copyright()).sync().unwrap(), html);
}

#[tokio::test]
async fn fails_for_a_disk_or_a_template_that_does_not_exist() {
    disks();

    for name in ["missing::list_users", "missing"] {
        let error = View::render(name, ()).await.unwrap_err();

        assert_eq!(error, ViewError::NotFound { name: name.into() });
        assert_eq!(View::render(name, ()).sync().unwrap_err(), error);
    }
}

#[tokio::test]
async fn renders_texts() {
    let data = json!({ "name": "Ana" });

    assert_eq!(
        View::render_raw("<h1>{{ name }}</h1>", &data)
            .await
            .unwrap(),
        "<h1>Ana</h1>"
    );
    assert_eq!(
        View::render_raw("<h1>{{ name }}</h1>", &data)
            .sync()
            .unwrap(),
        "<h1>Ana</h1>"
    );
    assert_eq!(
        View::render_raw("<h1>Hello</h1>", ()).sync().unwrap(),
        "<h1>Hello</h1>"
    );
}

#[tokio::test]
async fn renders_files_by_their_paths() {
    let absolute =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/views/components/copyright.edge");

    for path in [
        absolute,
        PathBuf::from("tests/views/components/copyright.edge"),
    ] {
        let html = View::render_raw_by_path(&path, copyright()).await.unwrap();

        assert!(html.contains("@athenna/view"));
        assert!(html.contains("Ana <ana@example.com>"));
        assert_eq!(
            View::render_raw_by_path(&path, copyright()).sync().unwrap(),
            html
        );
    }

    let error = View::render_raw_by_path("tests/views/missing.edge", ())
        .sync()
        .unwrap_err();

    assert!(matches!(error, ViewError::Read { .. }));
}

#[test]
fn gives_properties_and_functions_to_every_template() {
    View::add_property("package", "@athenna/view").unwrap();
    View::add_function("module", || "providers/ViewProvider");

    let html = View::render_raw("<h1>{{ package }}/{{ module() }}</h1>", ())
        .sync()
        .unwrap();

    assert_eq!(html, "<h1>@athenna/view/providers/ViewProvider</h1>");

    View::remove_property("package");
    View::remove_property("module");
    View::remove_property("missing");

    let html = View::render_raw("<h1>{{ package }}/{{ module }}</h1>", ())
        .sync()
        .unwrap();

    assert_eq!(html, "<h1>undefined/undefined</h1>");
}

#[test]
fn reads_the_data_before_the_properties_and_javascript_before_both() {
    View::add_property("name", "Lima").unwrap();
    View::add_property("Math", "a property").unwrap();

    assert_eq!(View::render_raw("{{ name }}", ()).sync().unwrap(), "Lima");
    assert_eq!(
        View::render_raw("{{ name }}", json!({ "name": "Ana" }))
            .sync()
            .unwrap(),
        "Ana"
    );
    assert_eq!(
        View::render_raw("{{ Math.max(1, 2) }}", ()).sync().unwrap(),
        "2"
    );
}

#[test]
fn a_render_cannot_change_a_property_for_the_next_one() {
    View::add_property("user", json!({ "name": "Ana" })).unwrap();

    let first = View::render_raw("@eval(user.name = 'Lima')\n{{ user.name }}", ());

    assert_eq!(first.sync().unwrap(), "Lima");
    assert_eq!(
        View::render_raw("{{ user.name }}", ()).sync().unwrap(),
        "Ana"
    );
}

#[test]
fn calls_functions_with_the_arguments_they_ask() {
    View::add_function("asset", |path: String| format!("/assets/{path}"));
    View::add_function("money", |cents: i64, currency: Option<String>| {
        format!(
            "{} {}.{:02}",
            currency.unwrap_or("USD".into()),
            cents / 100,
            cents % 100
        )
    });
    View::add_function("initials", |names: Vec<String>| -> Result<String, String> {
        match names.is_empty() {
            true => Err("there are no names".into()),
            false => Ok(names
                .iter()
                .filter_map(|name| name.chars().next())
                .collect()),
        }
    });

    let render = |text: &str| View::render_raw(text, ()).sync();

    assert_eq!(render("{{ asset('app.css') }}").unwrap(), "/assets/app.css");
    assert_eq!(
        render("{{ money(1990) }} {{ money(500, 'BRL') }}").unwrap(),
        "USD 19.90 BRL 5.00"
    );
    assert_eq!(render("{{ initials(['Ana', 'Lima']) }}").unwrap(), "AL");
    assert_eq!(render("{{ asset('a', 'extra') }}").unwrap(), "/assets/a");
    assert_eq!(
        render("{{ money(3980 / 2) }} {{ money(2 * 995) }}").unwrap(),
        "USD 19.90 USD 19.90"
    );
    assert_eq!(
        render("{{ money(['a', 'b'].length * 995) }}").unwrap(),
        "USD 19.90"
    );

    let error = render("{{ asset(7) }}").unwrap_err().to_string();

    assert_eq!(
        error,
        "The argument 1 of asset() is not valid (eval.edge:1:2)"
    );

    let error = render("{{ initials([]) }}").unwrap_err().to_string();

    assert_eq!(error, "there are no names (eval.edge:1:2)");
}

#[test]
fn keeps_the_order_of_the_fields_of_a_struct() {
    #[derive(Serialize)]
    struct Order {
        total: u32,
        id: u32,
    }

    #[derive(Serialize)]
    struct Page {
        order: Order,
    }

    let page = Page {
        order: Order { total: 42, id: 7 },
    };
    let html = View::render_raw(
        "@each((value, key) in order)\n{{ key }}={{ value }}\n@end\n{{ Object.keys(order) }}",
        page,
    );

    assert_eq!(html.sync().unwrap(), "total=42\nid=7\ntotal,id");
}

#[test]
fn fails_for_data_nested_deeper_than_a_template_reads() {
    let mut deep = json!("leaf");

    // The data is the level 0, so the text is at the level 128.
    for _ in 0..127 {
        deep = json!([deep]);
    }

    let html = View::render_raw("{{ deep.flat(200)[0] }}", json!({ "deep": &deep }));

    assert_eq!(html.sync().unwrap(), "leaf");

    let deeper = json!({ "deep": [deep] });
    let error = View::render_raw("{{ 1 }}", &deeper).sync().unwrap_err();

    assert_eq!(
        error.to_string(),
        "the data of a view is nested more than 128 levels deep"
    );
    assert!(View::add_property("deep", &deeper).is_err());

    View::add_function("deep_list", move || deeper.clone());

    let error = View::render_raw("{{ deep_list() }}", ())
        .sync()
        .unwrap_err();

    assert!(
        error
            .to_string()
            .starts_with("The result of deep_list() is nested more than 128 levels deep")
    );
}

#[test]
fn fails_for_data_that_is_not_an_object() {
    let error = View::render_raw("{{ name }}", ["Ana"]).sync().unwrap_err();

    assert_eq!(
        error.to_string(),
        "the data of a view must be an object, not a list"
    );
}

#[test]
fn creates_view_disks() {
    disks();
    View::create_view_disk(
        "test",
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/views/admin"),
    );

    assert_lists_the_users(&View::render("test::list_users", users()).sync().unwrap());

    View::create_view_disk("relative", "tests/views/admin");

    assert_lists_the_users(
        &View::render("relative::list_users", users())
            .sync()
            .unwrap(),
    );

    View::create_view_disk("default", "tests/views");

    assert_lists_the_users(&View::render("admin/list_users", users()).sync().unwrap());
}

#[test]
fn removes_view_disks() {
    View::create_view_disk("test", "tests/views/admin");

    assert!(View::has_view_disk("test"));
    assert!(View::has_view_disk("test::list_users"));

    View::remove_view_disk("missing");
    View::remove_view_disk("test");

    assert!(!View::has_view_disk("test"));
    assert_eq!(
        View::render("test::list_users", ()).sync().unwrap_err(),
        ViewError::NotFound {
            name: "test::list_users".into()
        }
    );
}

#[test]
fn keeps_the_names_inside_their_disk() {
    disks();

    // `tests/outside.edge` is a file outside of every disk.
    assert!(PathBuf::from("tests/outside.edge").is_file());

    for name in [
        "../outside",
        "admin::../../outside",
        "admin/../../outside",
        "./admin/list_users",
        "admin/./list_users",
        "admin/.",
        "admin::.",
        "admin\\..\\list_users",
        "\\admin\\list_users",
        "/etc/hosts",
        "admin::/etc/hosts",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/outside"),
    ] {
        assert_eq!(
            View::render(name, ()).sync().unwrap_err(),
            ViewError::NotFound { name: name.into() },
            "{name}"
        );
        assert!(!View::has_view_disk(name), "{name}");

        let error = View::render_raw("@include(name)", json!({ "name": name })).sync();

        assert_eq!(
            error.unwrap_err().to_string(),
            format!("the view `{name}` cannot be found (eval.edge:1:9)")
        );
    }
}

#[test]
fn creates_components() {
    View::create_component("ui.button", "<button>{{ content }}</button>").unwrap();

    let html = View::render("ui.button", json!({ "content": "Login" }))
        .sync()
        .unwrap();

    assert_eq!(html, "<button>Login</button>");
    assert_eq!(
        View::create_component("ui.button", ""),
        Err(ViewError::AlreadyExists {
            name: "ui.button".into()
        })
    );
}

#[test]
fn creates_components_from_files() {
    let absolute =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/views/components/copyright.edge");

    for path in [
        absolute,
        PathBuf::from("tests/views/components/copyright.edge"),
    ] {
        View::create_component_by_path("ui.copyright", &path).unwrap();

        let html = View::render("ui.copyright", copyright()).sync().unwrap();

        assert!(html.contains("@athenna/view"));
        assert!(html.contains("Ana <ana@example.com>"));
    }

    let error = View::create_component_by_path("missing", "tests/views/missing.edge");

    assert!(matches!(error, Err(ViewError::Read { .. })));
}

#[test]
fn removes_components() {
    View::create_component("ui.button", "<button>{{ content }}</button>").unwrap();

    assert!(View::has_component("ui.button"));

    View::remove_component("missing");
    View::remove_component("ui.button");

    assert!(!View::has_component("ui.button"));
    assert!(View::render("ui.button", ()).sync().is_err());
}

#[test]
fn creates_templates_replacing_the_ones_with_the_name() {
    View::create_template("ui.button", "<a>{{ content }}</a>");
    View::create_template("ui.button", "<button>{{ content }}</button>");

    let html = View::render("ui.button", json!({ "content": "Login" }))
        .sync()
        .unwrap();

    assert_eq!(html, "<button>Login</button>");
}

#[test]
fn creates_templates_from_files() {
    let absolute =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/views/components/copyright.edge");

    for path in [
        absolute,
        PathBuf::from("tests/views/components/copyright.edge"),
    ] {
        View::create_template_by_path("ui.copyright", &path).unwrap();

        assert!(
            View::render("ui.copyright", copyright())
                .sync()
                .unwrap()
                .contains("@athenna/view")
        );
    }

    View::create_template_by_path("missing", "tests/views/missing.edge").unwrap();

    assert!(!View::has_template("missing"));
}

#[test]
fn removes_templates() {
    View::create_template("ui.button", "<button>{{ content }}</button>");

    assert!(View::has_template("ui.button"));

    View::remove_template("missing");
    View::remove_template("ui.button");

    assert!(!View::has_template("ui.button"));
    assert!(!View::has_component("ui.button"));
    assert!(View::render("ui.button", ()).sync().is_err());
}

#[test]
fn tells_the_file_and_the_line_of_a_mistake() {
    View::create_template("broken", "line one\n{{ user.name }}");
    View::create_template("wrong", "line one\n{{ (a +) }}");
    View::create_template("page", "first\n@include('wrong')");

    let error = View::render("broken", ()).sync().unwrap_err();

    assert_eq!(
        error,
        ViewError::Template {
            message: "Cannot read properties of undefined (reading 'name')".into(),
            filename: "broken".into(),
            line: 2,
            column: 2,
        }
    );

    let error = View::render("page", ()).sync().unwrap_err();

    assert_eq!(error.to_string(), "Unexpected token \")\" (wrong:2:7)");
}

#[test]
fn a_render_runs_on_any_thread() {
    fn shared<T: Send>(_: &T) {}

    let render = View::render_raw("{{ 1 }}", ());

    shared(&render);
    shared(&render.into_future());
}

#[test]
fn reads_a_file_again_when_it_changes_out_of_production() {
    let folder = std::env::temp_dir().join(format!("athenna-view-{}", std::process::id()));

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("page.edge"), "one").unwrap();
    Config::set("app.environment", "development").unwrap();
    View::create_view_disk("temporary", &folder);

    assert_eq!(View::render("temporary::page", ()).sync().unwrap(), "one");

    std::fs::write(folder.join("page.edge"), "second").unwrap();

    assert_eq!(
        View::render("temporary::page", ()).sync().unwrap(),
        "second"
    );

    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn reads_a_file_once_in_production() {
    let folder = std::env::temp_dir().join(format!("athenna-view-{}", std::process::id()));

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("page.edge"), "one").unwrap();
    Config::set("app.environment", "production").unwrap();
    View::create_view_disk("temporary", &folder);

    assert_eq!(View::render("temporary::page", ()).sync().unwrap(), "one");

    std::fs::write(folder.join("page.edge"), "second").unwrap();

    assert_eq!(View::render("temporary::page", ()).sync().unwrap(), "one");

    std::fs::remove_dir_all(&folder).unwrap();
}

/// An async tag of the application that writes its children after a turn of the runtime.
struct Later;

impl AsyncTag for Later {
    fn block(&self) -> bool {
        true
    }

    async fn render(&self, tag: &mut TagCall) -> athenna_common::Result<()> {
        tokio::task::yield_now().await;

        let children = tag.children()?;

        tag.write_raw(&children);

        Ok(())
    }
}

/// A tag of the application that writes its children in a frame.
struct Frame;

impl Tag for Frame {
    fn block(&self) -> bool {
        true
    }

    fn render(&self, tag: &mut TagCall) -> athenna_common::Result<()> {
        let children = tag.children()?;

        tag.write_raw(&format!("[{children}]"));

        Ok(())
    }
}

#[test]
fn stops_before_the_stack_ends_when_it_reads_templates_on_the_way() {
    // Templates read for the first time at every height of the stack, each with one of the
    // deepest shapes: each render ends, with its text or an error.
    View::create_template(
        "walk",
        "@if(n > 0)\n@each(n in [n - 1])\n@include('walk')\n@end\n@else\n@include(cold)\n@end",
    );
    // The same walk through components, and through slots that write components.
    View::create_template(
        "walk_component",
        "@if(n > 0)\n@!component('walk_component', { n: n - 1, cold })\n@else\n@include(cold)\n@end",
    );
    View::create_template("wrap", "{{{ $slots.main() }}}");
    View::create_template(
        "walk_slot",
        "@if(n > 0)\n@component('wrap')\n@each(n in [n - 1])\n@include('walk_slot')\n@end\n@end\n@else\n@include(cold)\n@end",
    );
    // A render with `.await` waits for each slot.
    View::create_template("wrap_await", "{{{ await $slots.main() }}}");
    View::create_template(
        "walk_slot_await",
        "@if(n > 0)\n@component('wrap_await')\n@each(n in [n - 1])\n@include('walk_slot_await')\n@end\n@end\n@else\n@include(cold)\n@end",
    );

    let blocks = |depth: usize, inner: &str| {
        format!(
            "{}{inner}\n{}",
            "@each(item in [1])\n".repeat(depth),
            "@end\n".repeat(depth)
        )
    };
    let parens = |depth: usize| format!("{{{{ {}1{} }}}}", "(".repeat(depth), ")".repeat(depth));
    // Shapes that render from the top of the stack, and shapes that may not.
    let shapes = [
        (blocks(63, "{{ 1 }}"), true),
        (parens(30), true),
        (blocks(63, &parens(63)), false),
        (
            format!("{}x\n{}", "@@if(true)\n".repeat(63), "@end\n".repeat(63)),
            false,
        ),
        (
            format!("{{{{ {}1{} }}}}", "`${".repeat(15), "}`".repeat(15)),
            false,
        ),
        (
            format!(
                "{}x\n{}",
                "@component('wrap')\n".repeat(63),
                "@end\n".repeat(63)
            ),
            false,
        ),
        (
            format!("{}x\n{}", "@pushTo('js')\n".repeat(63), "@end\n".repeat(63)),
            false,
        ),
        // A component written as a tag, and a tag of the application that writes its
        // children.
        (
            format!("{}x\n{}", "@card()\n".repeat(63), "@end\n".repeat(63)),
            false,
        ),
        (
            format!("{}x\n{}", "@frame()\n".repeat(63), "@end\n".repeat(63)),
            false,
        ),
    ];

    View::create_template("card", "{{{ $slots.main() }}}");
    View::add_tag("frame", Frame);
    // An async tag waits on a thread for blocking work: it has the stack the runtime
    // gives to those threads.
    View::add_tag("later", Later);
    View::create_template(
        "walk_async",
        "@if(n > 0)\n@later()\n@each(n in [n - 1])\n@include('walk_async')\n@end\n@end\n@else\n@include(cold)\n@end",
    );

    let thread = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .thread_stack_size(1024 * 1024)
                .build()
                .unwrap();

            for walk in [
                "walk",
                "walk_component",
                "walk_slot",
                "walk_slot_await",
                "walk_async",
            ] {
                for (shape, (template, renders)) in shapes.iter().enumerate() {
                    for n in 0..=100 {
                        let cold = format!("cold_{walk}_{shape}_{n}");

                        View::create_template(&cold, template);

                        let render = View::render(walk, json!({ "n": n, "cold": cold }));
                        let result = match walk {
                            "walk_slot_await" => futures_ready(render),
                            "walk_async" => runtime.block_on(render.into_future()),
                            _ => render.sync(),
                        };

                        match result {
                            Ok(_) => {}
                            Err(error) if n == 0 && *renders => {
                                unreachable!("{walk} {shape}: {error}")
                            }
                            Err(error) => assert!(
                                error
                                    .to_string()
                                    .starts_with("Maximum call stack size exceeded"),
                                "{walk} {shape}: {error}"
                            ),
                        }
                    }
                }
            }
        });

    thread.unwrap().join().unwrap();
}

#[test]
fn forgets_a_template_that_failed_deep_in_the_stack() {
    let folder = std::env::temp_dir().join(format!("athenna-view-{}", std::process::id()));
    let deep = format!(
        "{}{{{{ 1 }}}}\n{}",
        "@each(item in [1])\n".repeat(40),
        "@end\n".repeat(40)
    );

    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("deep.edge"), &deep).unwrap();
    Config::set("app.environment", "production").unwrap();
    View::create_view_disk("temporary", &folder);
    View::create_template("deep", &deep);
    View::create_template(
        "walk",
        "@if(n > 0)\n@each(n in [n - 1])\n@include('walk')\n@end\n@else\n@include(cold)\n@end",
    );

    // The first read of each one is deep in a render, at the height where it fails.
    for name in ["deep", "temporary::deep"] {
        let failed = (0..=100).any(|n| {
            let result = View::render("walk", json!({ "n": n, "cold": name })).sync();

            match result {
                Err(ViewError::Template { filename, .. }) => filename.contains("deep"),
                Ok(_) => false,
                Err(error) => unreachable!("{error}"),
            }
        });

        assert!(failed, "{name}");
        assert!(View::render(name, ()).sync().is_ok(), "{name}");
    }

    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn renders_what_calls_itself_not_too_deep_in_any_build() {
    let calls = View::render_raw(
        "{{ ((f) => f(f, 20))((self, n) => n <= 0 ? 0 : 1 + self(self, n - 1)) }}",
        (),
    );
    let callbacks = View::render_raw(
        "{{ ((f) => f(f, 12))((self, n) => n <= 0 ? 0 : [n].map(item => 1 + self(self, item - 1))[0]) }}",
        (),
    );

    // A build without optimizations has larger frames, so it stops sooner: near 40 calls
    // and 24 callbacks, and near 80 and 60 with optimizations.
    assert_eq!(calls.sync().unwrap(), "20");
    assert_eq!(callbacks.sync().unwrap(), "12");

    // A tree 60 levels deep, as the comments of a post, with a template that includes itself.
    let mut tree = json!({ "name": "leaf", "children": [] });

    for _ in 0..60 {
        tree = json!({ "name": "node", "children": [tree] });
    }

    View::create_template(
        "node",
        "{{ node.name }}\n@each(node in node.children)\n@include('node')\n@end",
    );

    let html = View::render("node", json!({ "node": tree }))
        .sync()
        .unwrap();

    assert_eq!(html.lines().count(), 61);
    assert!(html.ends_with("leaf"));

    // A component that writes itself, and slots that write components that write slots:
    // near 87 and 26 levels without optimizations, and 126 and 50 with them.
    View::create_template(
        "countdown",
        "@if(n > 0)\n{{ n }}\n@!component('countdown', { n: n - 1 })\n@end",
    );
    View::create_template("frame", "[{{{ await $slots.main() }}}]");
    View::create_template(
        "frames",
        "@if(n > 0)\n@component('frame')\n@each(n in [n - 1])\n@include('frames')\n@end\n@end\n@end",
    );

    let countdown = View::render("countdown", json!({ "n": 40 }))
        .sync()
        .unwrap();
    let frames = futures_ready(View::render("frames", json!({ "n": 12 }))).unwrap();

    assert_eq!(countdown.lines().count(), 40);
    assert_eq!(frames.matches('[').count(), 12);
}

/// The text of a render with `.await` that needs no runtime, as one without async
/// functions.
#[allow(clippy::unwrap_used)]
fn futures_ready(render: Render) -> Result<String, ViewError> {
    let mut future = render.into_future();
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());

    match std::pin::Pin::new(&mut future).poll(&mut context) {
        std::task::Poll::Ready(result) => result,
        std::task::Poll::Pending => unreachable!("the render waited"),
    }
}

#[tokio::test]
async fn waits_only_in_a_render_with_await() {
    View::add_function("asset", |path: String| format!("/assets/{path}"));
    View::create_template("waiting", "{{ await asset('app.css') }}");
    View::create_template("page", "@include('waiting')");

    assert_eq!(
        View::render("waiting", ()).await.unwrap(),
        "/assets/app.css"
    );
    assert_eq!(View::render("page", ()).await.unwrap(), "/assets/app.css");

    // As `renderSync` of Edge: a template with `await` fails, even where it is never reached.
    let message = "Make sure to render the template with .await before using an await expression";
    let error = View::render("page", ()).sync().unwrap_err();

    assert_eq!(error.to_string(), format!("{message} (waiting:1:2)"));

    let unreached = View::render_raw("@if(false)\n{{ await 1 }}\n@end\nok", ());

    assert_eq!(
        unreached.sync().unwrap_err().to_string(),
        format!("{message} (eval.edge:2:2)")
    );
    assert_eq!(
        View::render_raw("@if(false)\n{{ await 1 }}\n@end\nok", ())
            .await
            .unwrap(),
        "ok"
    );
}

#[allow(clippy::unwrap_used)]
fn async_functions() {
    View::add_function("double", async |number: i64| {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        number * 2
    });
    View::add_function("names", async || vec!["Ana", "Lima"]);
    View::add_function("broken", async |_: i64| -> Result<i64, String> {
        Err("the bank is down".into())
    });
    View::create_template("doubled", "{{ await double(n) }}");
}

#[tokio::test]
async fn waits_for_async_functions() {
    async_functions();

    let render = async |template: &str| View::render_raw(template, json!({ "n": 21 })).await;

    assert_eq!(render("{{ await double(n) }}").await.unwrap(), "42");
    assert_eq!(render("{{ (await double(2)) + 1 }}").await.unwrap(), "5");
    assert_eq!(
        render("@each(name in await names())\n{{ name }}\n@end")
            .await
            .unwrap(),
        "Ana\nLima"
    );
    assert_eq!(render("@include('doubled')").await.unwrap(), "42");

    // As JavaScript: without `await`, an async function gives a promise.
    assert_eq!(render("{{ double(1) }}").await.unwrap(), "[object Promise]");
    assert_eq!(render("{{ typeof double(1) }}").await.unwrap(), "object");
    assert_eq!(render("{{ double(1).length }}").await.unwrap(), "undefined");
    assert_eq!(
        render("{{ JSON.stringify(double(1)) }}").await.unwrap(),
        "{}"
    );

    assert_eq!(
        render("{{ await broken(1) }}")
            .await
            .unwrap_err()
            .to_string(),
        "the bank is down (eval.edge:1:2)"
    );

    // A render with `.sync()` cannot call it, and still renders the rest.
    let error = View::render_raw("{{ double(1) }}", ()).sync().unwrap_err();

    assert_eq!(
        error.to_string(),
        "The function double() is async: render the view with .await (eval.edge:1:2)"
    );
    assert_eq!(View::render_raw("{{ 1 }}", ()).sync().unwrap(), "1");
}

#[test]
fn waits_on_every_kind_of_runtime() {
    async_functions();

    let one = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let many = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    for runtime in [&one, &many] {
        let html =
            runtime.block_on(View::render("doubled", json!({ "n": 2 }).clone()).into_future());

        assert_eq!(html.unwrap(), "4");

        // Inside tasks, more of them than threads.
        let htmls = runtime.block_on(async {
            let tasks: Vec<_> = (0..20)
                .map(|n| tokio::spawn(View::render("doubled", json!({ "n": n })).into_future()))
                .collect();
            let mut htmls = Vec::new();

            for task in tasks {
                htmls.push(task.await.unwrap().unwrap());
            }

            htmls
        });

        assert_eq!(
            htmls,
            (0..20).map(|n| (n * 2).to_string()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn needs_a_runtime_only_to_wait() {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let mut plain = View::render_raw("{{ 1 }}", ()).into_future();

    // Without async functions, the render is ready at once, on any executor.
    assert!(matches!(
        std::pin::Pin::new(&mut plain).poll(&mut context),
        std::task::Poll::Ready(Ok(html)) if html == "1"
    ));

    async_functions();

    let mut waiting = View::render_raw("{{ await double(1) }}", ()).into_future();
    let std::task::Poll::Ready(Err(error)) = std::pin::Pin::new(&mut waiting).poll(&mut context)
    else {
        unreachable!("the render waited")
    };

    assert_eq!(
        error.to_string(),
        "The function double() is async: render the view inside a runtime of Tokio (eval.edge:1:2)"
    );
}

#[tokio::test]
#[should_panic(expected = "the function failed")]
async fn a_function_that_panics_panics_the_render() {
    View::add_function("panics", async || -> i64 { panic!("the function failed") });

    let _ = View::render_raw("{{ await panics() }}", ()).await;
}

/// Marks when the wait of a function ends, even when it is cancelled.
struct Ended(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[allow(clippy::unwrap_used)]
fn hanging_function() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ended.clone();

    View::add_function("hang", async move || {
        let _ended = Ended(flag.clone());

        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        1
    });

    ended
}

#[test]
fn gives_the_thread_back_when_nobody_waits_for_the_render() {
    async_functions();

    let ended = hanging_function();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();

    runtime.block_on(async {
        let render = View::render_raw("{{ await hang() }}", ()).into_future();

        // The client went away while the function waited.
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), render)
                .await
                .is_err()
        );

        let start = std::time::Instant::now();

        while !ended.load(std::sync::atomic::Ordering::SeqCst) {
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }

        // The only thread for blocking work is free again.
        let html = View::render_raw("{{ await double(2) }}", ()).await;

        assert_eq!(html.unwrap(), "4");
    });
}

#[test]
fn shuts_down_while_a_render_waits() {
    let ended = hanging_function();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    runtime.spawn(View::render_raw("{{ await hang() }}", ()).into_future());
    std::thread::sleep(std::time::Duration::from_millis(50));

    let start = std::time::Instant::now();

    // Dropping the runtime waits for its threads for blocking work.
    drop(runtime);

    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn stops_when_its_runtime_shut_down() {
    async_functions();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let handle = runtime.handle().clone();

    drop(runtime);

    let _inside = handle.enter();
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let mut render = View::render_raw("{{ await double(1) }}", ()).into_future();

    assert!(matches!(
        std::pin::Pin::new(&mut render).poll(&mut context),
        std::task::Poll::Ready(Err(ViewError::Stopped))
    ));
}
