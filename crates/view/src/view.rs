use std::collections::HashMap;
use std::future::IntoFuture;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll};

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::Value as Json;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::ViewError;
use crate::engine::edge;
use crate::engine::eval::{Budget, Function as Callable, Globals, NativeFn};
use crate::engine::globals::javascript;
use crate::engine::stack::Stack;
use crate::engine::value::{Collector, MAX_NESTING, Value};
use crate::function::{AnyFunction, Called, Erased, Function, Returned};
use crate::safe;
use crate::tag::{self, IntoTag, TagOrigin, TagSet};
use crate::template::{Template, compile_with, render};
use crate::views::{self, Global, Loader};
use crate::wait::{CANCELLED, Cancel, Wait, cancellable};

/// The views of the application: templates of Edge rendered with data.
///
/// A name is the path of a file of a disk without `.edge`: `users/show` is
/// `resources/views/users/show.edge` on the disk `default`, and `admin::users` is
/// `users.edge` on the disk `admin`. A template created in memory, as a component, comes
/// first. The name stays inside its disk: `../` and paths from the root are not found.
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
/// use serde_json::json;
///
/// View::create_template("docs.view.welcome", "Hello, {{ name }}!");
///
/// let html = View::render("docs.view.welcome", json!({ "name": "Ana" })).sync()?;
///
/// assert_eq!(html, "Hello, Ana!");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct View;

impl View {
    /// Render the template of a name with data: a struct that derives `Serialize`, a map,
    /// `json!({ ... })`, or `()` for none. `.await` runs it, and `.sync()` runs it
    /// without `.await`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), athenna_view::ViewError> {
    /// use athenna_view::prelude::*;
    /// use serde::Serialize;
    ///
    /// #[derive(Serialize)]
    /// struct Welcome {
    ///     name: String,
    /// }
    ///
    /// let html = View::render("emails/welcome", Welcome { name: "Ana".into() }).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn render(name: &str, data: impl Serialize) -> Render {
        Render::new(Source::Name(name.to_string()), data)
    }

    /// Render a text as a template. Its name in the errors is `eval.edge`.
    ///
    /// The template reads everything the templates of the application read, as its
    /// properties and functions. Never use it with a text written by the users of your
    /// application: add [`Render::safe()`] for those.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    /// use serde_json::json;
    ///
    /// let html = View::render_raw("<h1>{{ name }}</h1>", json!({ "name": "Ana" })).sync()?;
    ///
    /// assert_eq!(html, "<h1>Ana</h1>");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn render_raw(text: &str, data: impl Serialize) -> Render {
        Render::new(Source::Raw(text.to_string()), data)
    }

    /// Render the file of a path as a template, read again on each render. A relative
    /// path is inside the folder where the application runs.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), athenna_view::ViewError> {
    /// use athenna_view::prelude::*;
    /// use serde_json::json;
    ///
    /// let readme = View::render_raw_by_path("stubs/README.edge", json!({ "name": "Ana" })).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn render_raw_by_path(path: impl Into<PathBuf>, data: impl Serialize) -> Render {
        Render::new(Source::Path(views::absolute(path.into())), data)
    }

    /// Give a value to every template. The data of a render comes first.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::Data`] when the value cannot be written as JSON, or is
    /// nested more than 128 levels deep.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::add_property("site_name", "Athenna")?;
    ///
    /// assert_eq!(View::render_raw("{{ site_name }}", ()).sync()?, "Athenna");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn add_property(name: &str, value: impl Serialize) -> Result<(), ViewError> {
        let value = to_json(value)?;

        views::write().set_global(name, Global::Value(value));

        Ok(())
    }

    /// Remove a value of [`View::add_property()`] or a function of
    /// [`View::add_function()`]. A name that is not there is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::add_property("support_email", "Athenna")?;
    /// View::remove_property("support_email");
    ///
    /// assert_eq!(View::render_raw("{{ support_email }}", ()).sync()?, "undefined");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn remove_property(name: &str) {
        views::write().remove_global(name);
    }

    /// Give a function of Rust to every template, as `asset('app.css')`. See
    /// [`Function`] for the arguments and what it may return.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::add_function("asset", |path: String| format!("/assets/{path}"));
    /// View::add_function("double", async |number: i64| number * 2);
    ///
    /// # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
    /// let html = View::render_raw("{{ asset('app.css') }} {{ await double(21) }}", ()).await?;
    ///
    /// assert_eq!(html, "/assets/app.css 42");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// # })?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn add_function<Arguments: 'static>(name: &str, function: impl Function<Arguments>) {
        views::write().set_global(name, Global::Function(Arc::new(Erased::new(function))));
    }

    /// Give a tag to every template, as `@reverse('abc')`: a [`Tag`](crate::Tag), or an
    /// [`AsyncTag`](crate::AsyncTag) that waits for something. It replaces the tag with the
    /// name, even one of Edge, as `if`. A component with the name still wins over it, as in
    /// Edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Reverse;
    ///
    /// impl Tag for Reverse {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let text: String = tag.argument(0)?;
    ///
    ///         tag.write(&text.chars().rev().collect::<String>());
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("reverse", Reverse);
    ///
    /// assert_eq!(View::render_raw("@reverse('Ana')", ()).sync()?, "anA");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn add_tag<Kind: 'static>(name: &str, tag: impl IntoTag<Kind>) {
        let tag = tag::Erased(tag, PhantomData);

        views::write().set_tag(name, TagOrigin::App(Arc::new(tag)));
    }

    /// Remove a tag, even a tag of Edge: after `View::remove_tag("if")`,
    /// `@if` is text. A tag that is not there is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Year;
    ///
    /// impl Tag for Year {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write("2026");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("docsYear", Year);
    /// View::remove_tag("docsYear");
    ///
    /// assert_eq!(View::render_raw("@docsYear()", ()).sync()?, "@docsYear()");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn remove_tag(name: &str) {
        views::write().remove_tag(name);
    }

    /// Mount a folder as a disk of views. `default` is the disk of the names without
    /// `disk::`. A relative path is inside the folder where the application runs.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_view_disk("docs_create", "resources/emails");
    ///
    /// assert!(View::has_view_disk("docs_create"));
    /// ```
    pub fn create_view_disk(name: &str, path: impl Into<PathBuf>) {
        views::write().set_disk(name, views::absolute(path.into()));
    }

    /// Unmount a disk. A disk that is not there is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_view_disk("docs_remove", "resources/emails");
    /// View::remove_view_disk("docs_remove");
    ///
    /// assert!(!View::has_view_disk("docs_remove"));
    /// ```
    pub fn remove_view_disk(name: &str) {
        views::write().remove_disk(name);
    }

    /// Check if a disk has the name, or if the template of the name is a file of a disk.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_view_disk("docs_has", "resources/emails");
    ///
    /// assert!(View::has_view_disk("docs_has"));
    /// assert!(!View::has_view_disk("reports"));
    /// ```
    pub fn has_view_disk(name: &str) -> bool {
        views::read().has_disk(name)
    }

    /// Create a template in memory, as a component.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::AlreadyExists`] when a template has the name.
    /// [`View::create_template()`] replaces it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    /// use serde_json::json;
    ///
    /// View::create_component("docs.create_component.button", "<button>{{ text }}</button>")?;
    ///
    /// assert!(View::create_component("docs.create_component.button", "").is_err());
    /// assert_eq!(View::render("docs.create_component.button", json!({ "text": "Save" })).sync()?, "<button>Save</button>");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn create_component(name: &str, template: &str) -> Result<(), ViewError> {
        let mut views = views::write();

        if views.has_template(name) {
            return Err(ViewError::AlreadyExists {
                name: name.to_string(),
            });
        }

        views.set_template(name, template.to_string());

        Ok(())
    }

    /// Create a template in memory with the text of a file, replacing the one with the
    /// name. A relative path is inside the folder where the application runs.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::Read`] when the file cannot be read.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_view::prelude::*;
    ///
    /// View::create_component_by_path("button", "resources/views/components/button.edge")?;
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn create_component_by_path(name: &str, path: impl Into<PathBuf>) -> Result<(), ViewError> {
        let source = views::read_file(&views::absolute(path.into()))?;

        views::write().set_template(name, source);

        Ok(())
    }

    /// Check if a template in memory has the name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template("docs.has_component.button", "<button>{{ text }}</button>");
    ///
    /// assert!(View::has_component("docs.has_component.button"));
    /// ```
    pub fn has_component(name: &str) -> bool {
        views::read().has_template(name)
    }

    /// Remove a template in memory. A name that is not there is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template("docs.remove_component.button", "<button>{{ text }}</button>");
    /// View::remove_component("docs.remove_component.button");
    ///
    /// assert!(!View::has_component("docs.remove_component.button"));
    /// ```
    pub fn remove_component(name: &str) {
        views::write().remove_template(name);
    }

    /// Create a template in memory, replacing the one with the name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template("docs.create_template.greeting", "Hi, {{ name }}");
    /// View::create_template("docs.create_template.greeting", "Hello, {{ name }}");
    ///
    /// assert_eq!(View::render("docs.create_template.greeting", serde_json::json!({ "name": "Ana" })).sync()?, "Hello, Ana");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn create_template(name: &str, template: &str) {
        views::write().set_template(name, template.to_string());
    }

    /// Create a template in memory with the text of a file, replacing the one with the
    /// name. A file that does not exist creates nothing. A relative path is inside the
    /// folder where the application runs.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::Read`] when the file exists but cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template_by_path("missing", "resources/views/missing.edge")?;
    ///
    /// assert!(!View::has_template("missing"));
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn create_template_by_path(name: &str, path: impl Into<PathBuf>) -> Result<(), ViewError> {
        let path = views::absolute(path.into());

        if !path.is_file() {
            return Ok(());
        }

        let source = views::read_file(&path)?;

        views::write().set_template(name, source);

        Ok(())
    }

    /// Check a template for [`Render::safe()`] without rendering it, as when your user saves
    /// it. A value that is missing in the data is only seen when rendering.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::SafeTemplate`] for what `.safe()` does not accept, with its
    /// reason, its line and what was not accepted.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// assert!(View::validate_safe("Hello, {{ user.name }}").is_ok());
    ///
    /// let Err(ViewError::SafeTemplate { line, subject, .. }) =
    ///     View::validate_safe("{{ name.repeat(10) }}")
    /// else {
    ///     unreachable!()
    /// };
    ///
    /// assert_eq!(line, 1);
    /// assert_eq!(subject.as_deref(), Some("repeat()"));
    /// ```
    pub fn validate_safe(text: &str) -> Result<(), ViewError> {
        let _stack = Stack::measure();

        safe::compile(text, "eval.edge", &views::tags()).map(drop)
    }

    /// Check if a template in memory has the name. Components and templates are the same
    /// templates in memory: [`View::has_component()`] answers the same.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template("docs.has_template.greeting", "Hello, {{ name }}");
    ///
    /// assert!(View::has_template("docs.has_template.greeting"));
    /// assert!(!View::has_template("docs.has_template.farewell"));
    /// ```
    pub fn has_template(name: &str) -> bool {
        views::read().has_template(name)
    }

    /// Remove a template in memory, as [`View::remove_component()`] does. A name that is
    /// not there is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    ///
    /// View::create_template("docs.remove_template.greeting", "Hello, {{ name }}");
    /// View::remove_template("docs.remove_template.greeting");
    ///
    /// assert!(!View::has_template("docs.remove_template.greeting"));
    /// ```
    pub fn remove_template(name: &str) {
        views::write().remove_template(name);
    }
}

/// What a render renders.
#[derive(Debug)]
enum Source {
    /// A template of a disk or in memory.
    Name(String),
    /// A text.
    Raw(String),
    /// A file.
    Path(PathBuf),
}

/// A render of [`View::render()`], [`View::render_raw()`] or
/// [`View::render_raw_by_path()`]. `.await` runs it, and [`Render::sync()`] runs it
/// without `.await`. Only `.await` can call the async functions of
/// [`View::add_function()`].
///
/// # Examples
///
/// ```
/// use athenna_view::prelude::*;
///
/// let html = View::render_raw("{{ 1 + 1 }}", ()).sync()?;
///
/// assert_eq!(html, "2");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
#[derive(Debug)]
#[must_use = "a render does nothing until `.await` or `.sync()`"]
pub struct Render {
    source: Source,
    data: Result<Json, ViewError>,
    safe: bool,
}

impl Render {
    fn new(source: Source, data: impl Serialize) -> Render {
        Render {
            source,
            data: to_json(data),
            safe: false,
        }
    }

    /// Render the template as one written by the users of your application, as the text of
    /// a message they edit: it reads its data alone, with the tags and the expressions of
    /// the list below, within limits. Anything else fails with [`ViewError::SafeTemplate`].
    /// [`View::validate_safe()`] checks a template without rendering it.
    ///
    /// - **Tags**: `@if`, `@elseif`, `@else`, `@unless` and `@each` (with `@else`), as
    ///   `@each(item in list)` and `@each((item, index) in list)`, over a list, a text or an
    ///   object (`(value, key)`). Any other is refused, even the ones of
    ///   [`View::add_tag()`].
    /// - **Output**: `{{ }}` escapes HTML, `{{{ }}}` does not, `{{-- --}}` is a comment.
    ///   `@{{ }}` and `@@if()` are written as they are.
    /// - **Values**: the names of the data and nothing else (no globals, nor the properties
    ///   and functions of the application), texts, numbers, `true`, `false`, `null`,
    ///   template strings and lists (`['a', 'b']`).
    /// - **Access**: `a.b`, `a?.b`, `a[0]` (only a number written in the template) and the
    ///   `length` of texts and lists.
    /// - **Operators**: `!`, `-`, `+`, `*`, `/`, `%`, `<`, `<=`, `>`, `>=`, `==`, `!=`, `===`,
    ///   `!==`, `&&`, `||`, `??` and `a ? b : c`.
    /// - **Methods of a text**: `toUpperCase`, `toLowerCase`, `trim`, `includes`,
    ///   `startsWith`, `endsWith`, `indexOf`, `slice` and `split`.
    /// - **Methods of a list**: `join`, `includes`, `indexOf`, `slice`, and `some` and
    ///   `every` with `item => expression`.
    /// - **Functions**: `String(value)`.
    /// - **Refused names**, anywhere: `constructor`, `prototype`, `__proto__`,
    ///   `__defineGetter__`, `__defineSetter__`, `__lookupGetter__` and `__lookupSetter__`.
    /// - **Limits**: 100 000 characters of template, 100 000 characters of output and
    ///   1 000 000 steps (each expression, each item of a list or an object it goes through,
    ///   and one for each 8 bytes of a text it goes through).
    ///
    /// What is accepted writes the same as a render without `.safe()`: a value that does not
    /// exist is `undefined`, a list is joined by commas, and `==` and `+` convert the values
    /// as JavaScript. `format()` is in the list but always fails: the data is JSON, where a
    /// date is a text.
    ///
    /// `{{{ }}}` writes HTML as it is. If the output goes to a page, sanitize it.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    /// use serde_json::json;
    ///
    /// let html = View::render_raw("Hello, {{ user.name }}", json!({ "user": { "name": "Ana" } }))
    ///     .safe()
    ///     .sync()?;
    ///
    /// assert_eq!(html, "Hello, Ana");
    /// assert!(View::render_raw("{{ name.repeat(10) }}", ()).safe().sync().is_err());
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn safe(mut self) -> Render {
        self.safe = true;
        self
    }

    /// Run the render without `.await`.
    ///
    /// # Errors
    ///
    /// Fails with [`ViewError::NotFound`] when no template has the name,
    /// [`ViewError::Template`] for a mistake in the template, and also when it calls an async
    /// function, [`ViewError::Data`] when the data is not an object or is nested more than
    /// 128 levels deep, and [`ViewError::Read`] when its file cannot be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_view::prelude::*;
    /// use serde_json::json;
    ///
    /// let html = View::render_raw("{{ name }}", json!({ "name": "Ana" })).sync()?;
    ///
    /// assert_eq!(html, "Ana");
    /// assert!(View::render("missing", ()).sync().is_err());
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn sync(self) -> Result<String, ViewError> {
        let globals = views::read().globals();

        self.finish(Wait::Never, globals, views::tags())
    }

    /// Read the template and run it, with the properties and functions of `globals` and the
    /// tags of `tags`.
    fn finish(
        self,
        wait: Wait,
        globals: Arc<HashMap<String, Global>>,
        tags: Arc<TagSet>,
    ) -> Result<String, ViewError> {
        // One measure of the stack for reading the template and running it.
        let _stack = Stack::measure();

        if self.safe {
            return self.finish_safe(&tags);
        }

        let data = self.data?;
        let template = match self.source {
            Source::Name(name) => {
                views::load(&name, &tags).map_err(|load| load.into_error(&name))?
            }
            Source::Raw(text) => Arc::new(compile_with(&text, "eval.edge", &tags)?),
            Source::Path(path) => {
                let source = views::read_file(&path)?;

                Arc::new(compile_with(&source, &path.display().to_string(), &tags)?)
            }
        };

        run(&template, data, wait, globals, tags)
    }

    /// Read the template as one that is not trusted, and run it with its data alone. A
    /// template of a name or a path is read again on each render, and never kept.
    fn finish_safe(self, tags: &TagSet) -> Result<String, ViewError> {
        let data = self.data?;
        let (source, filename) = match self.source {
            Source::Name(name) => views::source(&name).map_err(|load| load.into_error(&name))?,
            Source::Raw(text) => (text, "eval.edge".to_string()),
            Source::Path(path) => (views::read_file(&path)?, path.display().to_string()),
        };
        let template = safe::compile(&source, &filename, tags)?;

        safe::run(&template, data)
    }
}

impl IntoFuture for Render {
    type Output = Result<String, ViewError>;
    type IntoFuture = RenderFuture;

    fn into_future(self) -> RenderFuture {
        RenderFuture(Rendering::Start(Some(self)))
    }
}

/// The render of a view that `.await` waits for, made by a [`Render`].
///
/// Without async functions, the render runs on its first poll, where it is awaited. With
/// one, it runs on a thread for blocking work of Tokio, where it waits for them.
#[must_use]
pub struct RenderFuture(Rendering);

/// Where a render that `.await` waits for is.
enum Rendering {
    /// It did not start. `None` once it ended.
    Start(Option<Render>),
    /// It runs on a thread of its own, as it waits for async functions, until it ends or
    /// is cancelled.
    Thread(JoinHandle<Result<String, ViewError>>, Arc<Cancel>),
}

impl Drop for RenderFuture {
    fn drop(&mut self) {
        if let Rendering::Thread(task, cancel) = &self.0
            && !task.is_finished()
        {
            cancel.cancel();
        }
    }
}

impl Future for RenderFuture {
    type Output = Result<String, ViewError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if let Rendering::Start(render) = &mut self.0 {
            let Some(render) = render.take() else {
                return Poll::Pending;
            };
            let globals = views::read().globals();
            let tags = views::tags();
            // A template that is not trusted calls no function nor tag of the application.
            let waits = !render.safe
                && (tags.waits()
                    || globals.values().any(
                        |global| matches!(global, Global::Function(function) if function.waits()),
                    ));

            match Handle::try_current() {
                Ok(handle) if waits => {
                    let cancel = Arc::new(Cancel::default());
                    let wait = Wait::Thread(handle.clone(), cancel.clone());
                    let task = handle.spawn_blocking(move || render.finish(wait, globals, tags));

                    self.0 = Rendering::Thread(task, cancel);
                }
                _ => return Poll::Ready(render.finish(Wait::Here, globals, tags)),
            }
        }

        match &mut self.0 {
            Rendering::Start(_) => Poll::Pending,
            Rendering::Thread(task, _) => Pin::new(task).poll(context).map(|result| match result {
                Ok(result) => result,
                // A function of the template that panics goes on as a render on this thread.
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(_) => Err(ViewError::Stopped),
            }),
        }
    }
}

/// A function of the application, as a template calls it in a render.
fn native(name: &str, function: Arc<dyn AnyFunction>, wait: &Wait) -> Arc<NativeFn> {
    let label: Arc<str> = name.into();
    let thread = match wait {
        Wait::Thread(handle, cancel) => Some((handle.clone(), cancel.clone())),
        Wait::Never | Wait::Here => None,
    };
    let never = matches!(wait, Wait::Never);

    Arc::new(move |arguments: Vec<Value>, _: &mut Budget| {
        if function.waits() && never {
            return Err(format!(
                "The function {label}() is async: render the view with .await"
            ));
        }

        if let Some((_, cancel)) = &thread
            && cancel.cancelled()
        {
            return Err(CANCELLED.into());
        }

        let arguments = arguments
            .iter()
            .map(|argument| argument.to_json().map(Option::unwrap_or_default))
            .collect::<Result<Vec<_>, _>>()?;
        let (output, promise) = match function.call(&label, arguments) {
            Called::Done(output) => (output?, false),
            Called::Waiting(future) => match &thread {
                Some((handle, cancel)) => {
                    let cancelled = Err(CANCELLED.to_string());

                    (
                        handle.block_on(cancellable(future, cancel, cancelled))?,
                        true,
                    )
                }
                None => {
                    return Err(format!(
                        "The function {label}() is async: render the view inside a runtime of Tokio"
                    ));
                }
            },
        };

        if nesting(&output) > MAX_NESTING {
            return Err(format!(
                "The result of {label}() is nested more than {MAX_NESTING} levels deep"
            ));
        }

        let value = returned_value(output);

        // As JavaScript: an async function gives a promise, that `await` reads.
        Ok(if promise {
            Value::Promise(Rc::new(value))
        } else {
            value
        })
    })
}

/// How deep a result of a function is nested, past [`MAX_NESTING`] when it is deeper.
fn nesting(returned: &Returned) -> usize {
    match returned {
        Returned::Json(json) if too_deep(json) => MAX_NESTING + 1,
        Returned::Json(json) => depth(json),
        Returned::Html(_) => 0,
        Returned::List(items) => 1 + items.iter().map(nesting).max().unwrap_or(0),
    }
}

/// How deep a value of JSON is nested, for one not deeper than [`MAX_NESTING`].
fn depth(json: &Json) -> usize {
    match json {
        Json::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
        Json::Object(entries) => 1 + entries.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

/// The result of a function as a value of a template: HTML stays safe.
fn returned_value(returned: Returned) -> Value {
    match returned {
        Returned::Json(json) => Value::from_json(&json),
        Returned::Html(html) => Value::Safe(html.into()),
        Returned::List(items) => Value::array(items.into_iter().map(returned_value).collect()),
    }
}

/// Render a template with the data, the properties and the functions.
fn run(
    template: &Template,
    data: Json,
    wait: Wait,
    globals: Arc<HashMap<String, Global>>,
    tags: Arc<TagSet>,
) -> Result<String, ViewError> {
    let _collector = Collector::start();
    let state = state(data)?;
    let sync = matches!(wait, Wait::Never);
    let functions = wait.clone();
    let globals = Globals::new(move |name| {
        // As Edge: a property or a function of the application comes before a global of
        // Edge with the same name.
        javascript(name)
            .or_else(|| match globals.get(name)? {
                Global::Value(value) => Some(Value::from_json(value)),
                Global::Function(function) => Some(Value::Function(Rc::new(Callable::Native {
                    name: name.into(),
                    call: native(name, function.clone(), &functions),
                }))),
            })
            .or_else(|| edge::global(name))
    });

    let mut budget = Budget::default();

    budget.sync = sync;

    Ok(render(
        template,
        state,
        globals,
        &mut budget,
        Rc::new(Loader(tags)),
        wait,
    )?)
}

/// The names of the data of a render: the keys of an object, or none for `null`.
pub(crate) fn state(data: Json) -> Result<IndexMap<Arc<str>, Value>, ViewError> {
    match data {
        Json::Null => Ok(IndexMap::new()),
        Json::Object(entries) => Ok(entries
            .iter()
            .map(|(name, value)| (Arc::from(name.as_str()), Value::from_json(value)))
            .collect()),
        other => Err(ViewError::Data {
            reason: format!("must be an object, not {}", kind(&other)),
        }),
    }
}

/// Data of a render or a property, as JSON, failing for one nested deeper than a template
/// reads.
fn to_json(data: impl Serialize) -> Result<Json, ViewError> {
    let json = serde_json::to_value(data).map_err(|error| ViewError::Data {
        reason: format!("cannot be written as JSON: {error}"),
    })?;

    if too_deep(&json) {
        return Err(ViewError::Data {
            reason: format!("is nested more than {MAX_NESTING} levels deep"),
        });
    }

    Ok(json)
}

/// Whether a value is nested deeper than a template reads: past [`MAX_NESTING`] levels.
pub(crate) fn too_deep(json: &Json) -> bool {
    let mut stack = vec![(json, 0)];

    while let Some((value, depth)) = stack.pop() {
        if depth > MAX_NESTING {
            return true;
        }

        match value {
            Json::Array(items) => stack.extend(items.iter().map(|item| (item, depth + 1))),
            Json::Object(entries) => stack.extend(entries.values().map(|item| (item, depth + 1))),
            _ => {}
        }
    }

    false
}

/// The kind of a value of JSON, for a message.
fn kind(json: &Json) -> &'static str {
    match json {
        Json::Null => "null",
        Json::Bool(_) => "a boolean",
        Json::Number(_) => "a number",
        Json::String(_) => "a text",
        Json::Array(_) => "a list",
        Json::Object(_) => "an object",
    }
}
