//! The tags of the application, given to [`View::add_tag()`](crate::View::add_tag), and the
//! set of tags a template is read with: the ones of Edge, the ones of the application and
//! the components written as tags, as `@!button()`.

use std::collections::HashMap;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use athenna_common::{Exception, Result};
use serde::de::DeserializeOwned;
use serde_json::Value as Json;

use crate::engine::case::camel_case;
use crate::engine::escape;
use crate::engine::eval::Budget;
use crate::lexer::{TagDefinition, Tags};
use crate::template::TemplateError;

/// A tag of the application, as `@reverse('abc')`, given to
/// [`View::add_tag()`](crate::View::add_tag). It receives the arguments, already
/// calculated, and writes its output.
///
/// A tag that waits for something async is an [`AsyncTag`].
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
/// assert_eq!(View::render_raw("@reverse('abc')", ()).sync()?, "cba");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
pub trait Tag: Send + Sync + 'static {
    /// Whether the tag has children and ends with `@end`, as `@if`. `false` when not
    /// written.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Shout;
    ///
    /// impl Tag for Shout {
    ///     fn block(&self) -> bool {
    ///         true
    ///     }
    ///
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let children = tag.children()?;
    ///
    ///         tag.write_raw(&children.to_uppercase());
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("shout", Shout);
    ///
    /// assert_eq!(View::render_raw("@shout()\nhello\n@end", ()).sync()?, "HELLO");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    fn block(&self) -> bool {
        false
    }

    /// Whether the tag takes arguments between parentheses, as `@reverse('abc')`. `true`
    /// when not written. Without it, the tag is only `@name`, as `@else`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Line;
    ///
    /// impl Tag for Line {
    ///     fn seekable(&self) -> bool {
    ///         false
    ///     }
    ///
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write_raw("<hr>");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("line", Line);
    ///
    /// assert_eq!(View::render_raw("@line", ()).sync()?, "<hr>");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    fn seekable(&self) -> bool {
        true
    }

    /// Whether the line break after the tag is left out, as after `@let`. `false` when not
    /// written.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Mark;
    ///
    /// impl Tag for Mark {
    ///     fn no_new_line(&self) -> bool {
    ///         true
    ///     }
    ///
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write("*");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("mark", Mark);
    ///
    /// assert_eq!(View::render_raw("@mark()\nDone", ()).sync()?, "*Done");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    fn no_new_line(&self) -> bool {
        false
    }

    /// Write what the tag writes. An error stops the render with its message, at the line
    /// of the tag.
    ///
    /// # Errors
    ///
    /// The error the tag gives, as an argument that is not valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::{Exception, Result};
    /// use athenna_view::prelude::*;
    ///
    /// struct Stars;
    ///
    /// impl Tag for Stars {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let count: usize = tag.argument(0)?;
    ///
    ///         if count > 5 {
    ///             return Err(Exception::new("A rating has up to 5 stars"));
    ///         }
    ///
    ///         tag.write(&"*".repeat(count));
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("stars", Stars);
    ///
    /// assert_eq!(View::render_raw("@stars(3)", ()).sync()?, "***");
    /// assert!(View::render_raw("@stars(9)", ()).sync().is_err());
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    fn render(&self, tag: &mut TagCall) -> Result<()>;
}

/// A tag of the application that waits for something async, given to
/// [`View::add_tag()`](crate::View::add_tag), as a [`Tag`] with `async fn render`.
///
/// Only a render with `.await` runs it: the render goes to a thread of its own and waits
/// there, while the other tasks go on. A render with `.sync()` that reaches it fails.
///
/// # Examples
///
/// ```
/// use athenna_common::Result;
/// use athenna_view::prelude::*;
///
/// struct Greeting;
///
/// impl AsyncTag for Greeting {
///     async fn render(&self, tag: &mut TagCall) -> Result<()> {
///         let name: String = tag.argument(0)?;
///         let greeting = tokio::task::spawn_blocking(move || format!("Hello, {name}!")).await?;
///
///         tag.write(&greeting);
///
///         Ok(())
///     }
/// }
///
/// # #[tokio::main]
/// # async fn main() -> Result<(), athenna_view::ViewError> {
/// View::add_tag("greeting", Greeting);
///
/// assert_eq!(View::render_raw("@greeting('Ana')", ()).await?, "Hello, Ana!");
/// assert!(View::render_raw("@greeting('Ana')", ()).sync().is_err());
/// # Ok(())
/// # }
/// ```
#[allow(async_fn_in_trait)]
pub trait AsyncTag: Send + Sync + 'static {
    /// Whether the tag has children and ends with `@end`, as [`Tag::block()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Later;
    ///
    /// impl AsyncTag for Later {
    ///     fn block(&self) -> bool {
    ///         true
    ///     }
    ///
    ///     async fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let children = tag.children()?;
    ///
    ///         tag.write_raw(children.trim());
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), athenna_view::ViewError> {
    /// View::add_tag("later", Later);
    ///
    /// assert_eq!(View::render_raw("@later()\n  Done\n@end", ()).await?, "Done");
    /// # Ok(())
    /// # }
    /// ```
    fn block(&self) -> bool {
        false
    }

    /// Whether the tag takes arguments between parentheses, as [`Tag::seekable()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Now;
    ///
    /// impl AsyncTag for Now {
    ///     fn seekable(&self) -> bool {
    ///         false
    ///     }
    ///
    ///     async fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write("now");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), athenna_view::ViewError> {
    /// View::add_tag("now", Now);
    ///
    /// assert_eq!(View::render_raw("@now", ()).await?, "now");
    /// # Ok(())
    /// # }
    /// ```
    fn seekable(&self) -> bool {
        true
    }

    /// Whether the line break after the tag is left out, as [`Tag::no_new_line()`].
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Hidden;
    ///
    /// impl AsyncTag for Hidden {
    ///     fn no_new_line(&self) -> bool {
    ///         true
    ///     }
    ///
    ///     async fn render(&self, _tag: &mut TagCall) -> Result<()> {
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), athenna_view::ViewError> {
    /// View::add_tag("hidden", Hidden);
    ///
    /// assert_eq!(View::render_raw("@hidden()\nDone", ()).await?, "Done");
    /// # Ok(())
    /// # }
    /// ```
    fn no_new_line(&self) -> bool {
        false
    }

    /// Write what the tag writes, waiting for what it needs.
    ///
    /// # Errors
    ///
    /// The error the tag gives, as an argument that is not valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Total;
    ///
    /// impl AsyncTag for Total {
    ///     async fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let prices: Vec<u32> = tag.argument(0)?;
    ///         let total = tokio::task::spawn_blocking(move || prices.iter().sum::<u32>()).await?;
    ///
    ///         tag.write(&total.to_string());
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// # #[tokio::main]
    /// # async fn main() -> Result<(), athenna_view::ViewError> {
    /// View::add_tag("total", Total);
    ///
    /// assert_eq!(View::render_raw("@total([10, 20])", ()).await?, "30");
    /// # Ok(())
    /// # }
    /// ```
    async fn render(&self, tag: &mut TagCall) -> Result<()>;
}

/// A [`Tag`] or an [`AsyncTag`], as [`View::add_tag()`](crate::View::add_tag) takes.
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
/// View::add_tag("year", Year); // `Year` is an `IntoTag`
///
/// assert_eq!(View::render_raw("@year()", ()).sync()?, "2026");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
pub trait IntoTag<Kind>: Send + Sync + 'static {
    /// Whether the tag waits for something async.
    #[doc(hidden)]
    const WAITS: bool;

    /// How the lexer reads the tag: block, seekable and without a new line.
    #[doc(hidden)]
    fn definition(&self) -> (bool, bool, bool);

    /// Render the tag.
    #[doc(hidden)]
    fn render_tag<'a>(&'a self, tag: &'a mut TagCall) -> Rendered<'a>;
}

/// What a render of a tag gives: its result, or what an async tag waits for.
#[doc(hidden)]
pub enum Rendered<'a> {
    /// The result.
    Done(Result<()>),
    /// What gives the result of an async tag.
    Waiting(Pin<Box<dyn Future<Output = Result<()>> + 'a>>),
}

/// Marks the [`Tag`]s.
#[doc(hidden)]
pub struct Plain;

/// Marks the [`AsyncTag`]s.
#[doc(hidden)]
pub struct Awaited;

impl<T: Tag> IntoTag<Plain> for T {
    const WAITS: bool = false;

    fn definition(&self) -> (bool, bool, bool) {
        (self.block(), self.seekable(), self.no_new_line())
    }

    fn render_tag<'a>(&'a self, tag: &'a mut TagCall) -> Rendered<'a> {
        Rendered::Done(self.render(tag))
    }
}

impl<T: AsyncTag> IntoTag<Awaited> for T {
    const WAITS: bool = true;

    fn definition(&self) -> (bool, bool, bool) {
        (self.block(), self.seekable(), self.no_new_line())
    }

    fn render_tag<'a>(&'a self, tag: &'a mut TagCall) -> Rendered<'a> {
        Rendered::Waiting(Box::pin(self.render(tag)))
    }
}

/// The render of the children of a block tag, with the budget of the render.
pub(crate) type Children =
    Box<dyn FnMut(&mut Budget) -> std::result::Result<String, TemplateError>>;

/// A call of a [`Tag`] or an [`AsyncTag`] in a template: its arguments, its children and
/// what it writes.
///
/// # Examples
///
/// ```
/// use athenna_common::Result;
/// use athenna_view::prelude::*;
///
/// struct Badge;
///
/// impl Tag for Badge {
///     fn render(&self, tag: &mut TagCall) -> Result<()> {
///         let label: String = tag.argument(0)?;
///
///         tag.write_raw("<span>");
///         tag.write(&label);
///         tag.write_raw("</span>");
///
///         Ok(())
///     }
/// }
///
/// View::add_tag("badge", Badge);
///
/// assert_eq!(View::render_raw("@badge('<new>')", ()).sync()?, "<span>&lt;new&gt;</span>");
/// # Ok::<(), athenna_view::ViewError>(())
/// ```
pub struct TagCall {
    name: Arc<str>,
    arguments: Vec<Json>,
    children: Option<Children>,
    /// The budget of the render, while the tag runs.
    budget: Budget,
    output: String,
    /// The error of the children, with its own file and line.
    failure: Option<TemplateError>,
}

impl TagCall {
    pub(crate) fn new(
        name: Arc<str>,
        arguments: Vec<Json>,
        children: Option<Children>,
        budget: Budget,
    ) -> TagCall {
        TagCall {
            name,
            arguments,
            children,
            budget,
            output: String::new(),
            failure: None,
        }
    }

    /// What the tag wrote, the error of its children and the budget of the render.
    pub(crate) fn finish(self) -> (String, Option<TemplateError>, Budget) {
        (self.output, self.failure, self.budget)
    }
    /// The argument at `index`, from 0, as the type asked: `String`, `i64`, a struct that
    /// derives `Deserialize`... A missing argument is `null`, so it fits an `Option`.
    ///
    /// # Errors
    ///
    /// Fails when the argument does not fit the type, with a message that never has its
    /// value.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Price;
    ///
    /// impl Tag for Price {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let cents: i64 = tag.argument(0)?;
    ///         let currency: Option<String> = tag.argument(1)?;
    ///
    ///         tag.write(&format!("{} {}", currency.unwrap_or("USD".into()), cents / 100));
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("price", Price);
    ///
    /// assert_eq!(View::render_raw("@price(1990)", ()).sync()?, "USD 19");
    /// assert!(View::render_raw("@price('free')", ()).sync().is_err());
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn argument<T: DeserializeOwned>(&self, index: usize) -> Result<T> {
        let value = self.arguments.get(index).cloned().unwrap_or(Json::Null);

        // The message has the tag and the position, never the value of the data.
        serde_json::from_value(value).map_err(|_| {
            Exception::new(format!(
                "The argument {} of @{}() is not valid",
                index + 1,
                self.name
            ))
        })
    }

    /// Render the children of a block tag and give what they write. A tag that is not a
    /// block has none. As in Edge, they are in the block of the tag, so a `@let` of theirs
    /// is seen after the tag.
    ///
    /// # Errors
    ///
    /// Fails with the error of a child, which the render gives at the line of the child.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Twice;
    ///
    /// impl Tag for Twice {
    ///     fn block(&self) -> bool {
    ///         true
    ///     }
    ///
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         let children = tag.children()?;
    ///
    ///         tag.write_raw(&children.repeat(2));
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("twice", Twice);
    ///
    /// assert_eq!(View::render_raw("@twice()\nHi\n@end", ()).sync()?, "Hi\nHi");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn children(&mut self) -> Result<String> {
        let Some(children) = self.children.as_mut() else {
            return Ok(String::new());
        };

        children(&mut self.budget).map_err(|error| {
            let exception = Exception::new(error.message.clone());

            self.failure = Some(error);
            exception
        })
    }

    /// Write a text, escaped as `{{ }}` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Quote;
    ///
    /// impl Tag for Quote {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write("\"Hi\" & <bye>");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("quote", Quote);
    ///
    /// assert_eq!(View::render_raw("@quote()", ()).sync()?, "&quot;Hi&quot; &amp; &lt;bye&gt;");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn write(&mut self, text: &str) {
        self.output.push_str(&escape(text));
    }

    /// Write HTML as it is, as `{{{ }}}` does.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::Result;
    /// use athenna_view::prelude::*;
    ///
    /// struct Break;
    ///
    /// impl Tag for Break {
    ///     fn render(&self, tag: &mut TagCall) -> Result<()> {
    ///         tag.write_raw("<br>");
    ///
    ///         Ok(())
    ///     }
    /// }
    ///
    /// View::add_tag("break", Break);
    ///
    /// assert_eq!(View::render_raw("@break()", ()).sync()?, "<br>");
    /// # Ok::<(), athenna_view::ViewError>(())
    /// ```
    pub fn write_raw(&mut self, html: &str) {
        self.output.push_str(html);
    }
}

/// A tag of the application, without its kind.
pub(crate) trait AnyTag: Send + Sync {
    /// Whether the tag waits for something async.
    fn waits(&self) -> bool;

    /// How the lexer reads the tag.
    fn definition(&self) -> TagDefinition;

    /// Render the tag.
    fn render<'a>(&'a self, tag: &'a mut TagCall) -> Rendered<'a>;
}

/// A tag of [`View::add_tag()`](crate::View::add_tag) with its kind left out.
pub(crate) struct Erased<T, Kind>(pub(crate) T, pub(crate) PhantomData<fn() -> Kind>);

impl<T: IntoTag<Kind>, Kind> AnyTag for Erased<T, Kind> {
    fn waits(&self) -> bool {
        T::WAITS
    }

    fn definition(&self) -> TagDefinition {
        let (block, seekable, no_new_line) = self.0.definition();

        TagDefinition {
            block,
            seekable,
            no_new_line,
        }
    }

    fn render<'a>(&'a self, tag: &'a mut TagCall) -> Rendered<'a> {
        self.0.render_tag(tag)
    }
}

/// A tag a name has, before the components.
#[derive(Clone)]
pub(crate) enum TagOrigin {
    /// A tag of Edge, as `@if`.
    BuiltIn(TagDefinition),
    /// A tag of the application.
    App(Arc<dyn AnyTag>),
}

/// The tags of Edge and how the lexer reads them.
pub(crate) fn built_in() -> HashMap<String, TagOrigin> {
    let tag = |block, seekable, no_new_line| {
        TagOrigin::BuiltIn(TagDefinition {
            block,
            seekable,
            no_new_line,
        })
    };

    HashMap::from([
        ("if".into(), tag(true, true, false)),
        ("elseif".into(), tag(false, true, false)),
        ("else".into(), tag(false, false, false)),
        ("unless".into(), tag(true, true, false)),
        ("each".into(), tag(true, true, false)),
        ("let".into(), tag(false, true, true)),
        ("assign".into(), tag(false, true, true)),
        ("eval".into(), tag(false, true, true)),
        ("include".into(), tag(false, true, false)),
        ("includeIf".into(), tag(false, true, false)),
        ("component".into(), tag(true, true, false)),
        ("slot".into(), tag(true, true, true)),
        ("inject".into(), tag(false, true, true)),
        ("newError".into(), tag(false, true, true)),
        ("pushTo".into(), tag(true, true, true)),
        ("pushOnceTo".into(), tag(true, true, true)),
        ("stack".into(), tag(false, true, false)),
    ])
}

/// The name of the tag of a component, from its path inside `components/` without `.edge`,
/// as Edge: `user-card` is `userCard`, and `form/input/index` is `form.input`.
pub(crate) fn component_tag(path: &str) -> String {
    path.split('/')
        .enumerate()
        .filter(|(index, segment)| *index == 0 || *segment != "index")
        .map(|(_, segment)| camel_case(segment))
        .collect::<Vec<_>>()
        .join(".")
}

/// The tags of the components of one disk, by name, with the path of each file inside
/// `components/`. Of two files with the same name, the last one by path wins.
pub(crate) fn disk_components(files: &[String]) -> HashMap<String, String> {
    files
        .iter()
        .map(|file| (component_tag(file), file.clone()))
        .collect()
}

/// Counts the sets of tags, so a template read with one is read again with another.
static VERSION: AtomicU64 = AtomicU64::new(1);

/// The tags a template is read with, the same for every template of a render.
pub(crate) struct TagSet {
    /// Tells this set from the others: a template read with another one is read again.
    pub(crate) version: u64,
    /// The tags of Edge that were not removed, and the ones of the application.
    tags: Arc<HashMap<String, TagOrigin>>,
    /// How the lexer reads them.
    lexer: Tags,
    /// The tags of the templates in memory, which are components when the disk `default`
    /// is mounted, with their names.
    memory: Arc<HashMap<String, String>>,
    /// The tags of the files in `components/` of each disk, in the order the disks were
    /// mounted.
    disks: Vec<(String, Arc<HashMap<String, String>>)>,
    /// Whether a tag of the application is async.
    waits: bool,
}

impl TagSet {
    pub(crate) fn new(
        tags: Arc<HashMap<String, TagOrigin>>,
        memory: Arc<HashMap<String, String>>,
        disks: Vec<(String, Arc<HashMap<String, String>>)>,
    ) -> TagSet {
        let lexer = tags
            .iter()
            .map(|(name, kind)| {
                let definition = match kind {
                    TagOrigin::BuiltIn(definition) => *definition,
                    TagOrigin::App(tag) => tag.definition(),
                };

                (name.clone(), definition)
            })
            .collect();
        let waits = tags
            .values()
            .any(|kind| matches!(kind, TagOrigin::App(tag) if tag.waits()));

        TagSet {
            version: VERSION.fetch_add(1, Ordering::Relaxed),
            tags,
            lexer,
            memory,
            disks,
            waits,
        }
    }

    /// The tags of Edge alone, without components.
    #[cfg(test)]
    pub(crate) fn built_in() -> &'static TagSet {
        static BUILT_IN: std::sync::LazyLock<TagSet> = std::sync::LazyLock::new(|| TagSet {
            version: 0,
            ..TagSet::new(Arc::new(built_in()), Arc::default(), Vec::new())
        });

        &BUILT_IN
    }

    /// Whether a name is the tag of a component.
    pub(crate) fn is_component(&self, name: &str) -> bool {
        self.disks.iter().any(|(disk, files)| match disk.as_str() {
            "default" => files.contains_key(name) || self.memory.contains_key(name),
            disk => name
                .strip_prefix(disk)
                .and_then(|name| name.strip_prefix('.'))
                .is_some_and(|name| files.contains_key(name)),
        })
    }

    /// How the lexer reads the tags.
    pub(crate) fn lexer(&self) -> &Tags {
        &self.lexer
    }

    /// The tag a name has, without the components.
    pub(crate) fn kind(&self, name: &str) -> Option<&TagOrigin> {
        self.tags.get(name)
    }

    /// Whether a tag of the application is async.
    pub(crate) fn waits(&self) -> bool {
        self.waits
    }

    /// The template of the component a tag names, as `components/button`, or
    /// `admin::components/panel` for `@!admin.panel()`. As Edge, the last disk mounted
    /// wins, and on the disk `default` a file wins over a template in memory.
    pub(crate) fn component(&self, name: &str) -> Option<String> {
        self.disks.iter().rev().find_map(|(disk, files)| {
            if disk == "default" {
                return files
                    .get(name)
                    .map(|file| format!("components/{file}"))
                    .or_else(|| self.memory.get(name).cloned());
            }

            let file = files.get(name.strip_prefix(disk)?.strip_prefix('.')?)?;

            Some(format!("{disk}::components/{file}"))
        })
    }
}
