//! The disks, the templates in memory and the values every template sees, shared by the
//! whole program, and the templates read from files, kept once read.

use std::collections::HashMap;
use std::path::{Component, Path as StdPath, PathBuf};
use std::sync::{Arc, LazyLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::SystemTime;

use athenna_common::Path;
use athenna_config::{App, Config};
use indexmap::IndexMap;
use serde_json::Value as Json;

use crate::engine::value::MAX_NESTING;
use crate::function::AnyFunction;
use crate::tag::{TagOrigin, TagSet, built_in, component_tag, disk_components};
use crate::template::{PartialError, Partials, Template, TemplateError, compile_with};
use crate::view::too_deep;
use crate::{ViewConfig, ViewError};

/// A value of [`View::add_property()`](crate::View::add_property) or a function of
/// [`View::add_function()`](crate::View::add_function).
#[derive(Clone)]
pub(crate) enum Global {
    /// A value, made again for each render, so a render cannot change it for the next.
    Value(Json),
    /// A function.
    Function(Arc<dyn AnyFunction>),
}

/// A template created in memory, read on its first render.
pub(crate) struct Memory {
    source: String,
    /// Its name as a tag of a component, as `emails.welcome` for `emails/welcome`.
    tag: String,
    /// The template, once read, with the set of tags it was read with.
    template: RwLock<Option<Arc<Template>>>,
}

/// What the views of the program have.
pub(crate) struct Views {
    /// The folders, by the name of their disk, in the order they were mounted. `default`
    /// is the one of the names without `disk::`.
    disks: IndexMap<String, PathBuf>,
    /// The templates created in memory, as the components, in the order they were created.
    memory: IndexMap<String, Arc<Memory>>,
    /// The properties and the functions. A render keeps the ones it started with.
    globals: Arc<HashMap<String, Global>>,
    /// In production, a template read from a file is never read again, and the files of
    /// `components/` are listed once.
    production: bool,
    /// The tags of Edge that were not removed, and the ones of the application.
    tags: Arc<HashMap<String, TagOrigin>>,
    /// The tags of the templates in memory, with the name of the template of each one.
    memory_tags: Arc<HashMap<String, String>>,
    /// The files of `components/` of each disk, sorted, and their tags.
    scans: HashMap<String, Scan>,
    /// The set of tags of the next renders, made again after a change.
    tag_set: Option<Arc<TagSet>>,
}

impl Default for Views {
    fn default() -> Self {
        Views {
            disks: IndexMap::new(),
            memory: IndexMap::new(),
            globals: Arc::default(),
            production: false,
            tags: Arc::new(built_in()),
            memory_tags: Arc::default(),
            scans: HashMap::new(),
            tag_set: None,
        }
    }
}

/// The files of `components/` of a disk, sorted, and their tags, with the path of each
/// file.
type Scan = (Vec<String>, Arc<HashMap<String, String>>);

/// A template read from a file, with the date and the size of the file it was read from.
struct Read {
    stamp: (Option<SystemTime>, u64),
    template: Arc<Template>,
}

static VIEWS: LazyLock<RwLock<Views>> = LazyLock::new(|| {
    let mut views = Views::default();
    let _ = views.apply(&Config::get::<ViewConfig>());

    RwLock::new(views)
});

static FILES: LazyLock<RwLock<HashMap<PathBuf, Read>>> = LazyLock::new(RwLock::default);

/// The views, to read.
pub(crate) fn read() -> RwLockReadGuard<'static, Views> {
    VIEWS.read().unwrap_or_else(PoisonError::into_inner)
}

/// The views, to change.
pub(crate) fn write() -> RwLockWriteGuard<'static, Views> {
    VIEWS.write().unwrap_or_else(PoisonError::into_inner)
}

/// Apply the configuration `view` over the views, keeping what the application created
/// before, as a function of `View::add_function()`. Fails when the file of a component
/// cannot be read or a property is nested more than 128 levels deep, with the rest applied.
pub(crate) fn apply_config() -> Result<(), ViewError> {
    match write().apply(&Config::get::<ViewConfig>()) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// A path of a disk or of a file: as it is when absolute, else inside the folder where the
/// application runs.
pub(crate) fn absolute(path: impl AsRef<StdPath>) -> PathBuf {
    let path = path.as_ref();

    if path.is_absolute() {
        path.to_path_buf()
    } else {
        Path::pwd(path)
    }
}

/// Read a file of a template.
pub(crate) fn read_file(path: &StdPath) -> Result<String, ViewError> {
    std::fs::read_to_string(path).map_err(|error| ViewError::Read {
        path: path.display().to_string(),
        reason: error.to_string(),
    })
}

impl Views {
    /// Apply a configuration over the views: its disks, its properties and its components
    /// replace the ones with their names. Gives the first problem it found, as a file of a
    /// component it could not read, with the rest applied.
    fn apply(&mut self, config: &ViewConfig) -> Option<ViewError> {
        let mut error = None;

        self.production = Config::get::<App>().environment.is_production();
        self.set_disk("default", absolute(&config.disk));

        for (name, path) in &config.named_disks {
            self.set_disk(name, absolute(path));
        }

        for (name, value) in &config.properties {
            if too_deep(value) {
                error.get_or_insert(ViewError::Data {
                    reason: format!(
                        "has the property `{name}` nested more than {MAX_NESTING} levels deep"
                    ),
                });
                continue;
            }

            self.set_global(name, Global::Value(value.clone()));
        }

        for (name, path) in &config.components {
            match read_file(&absolute(path)) {
                Ok(source) => self.set_template(name, source),
                Err(problem) => {
                    error.get_or_insert(problem);
                }
            }
        }

        error
    }

    /// Mount a folder as a disk, replacing the one with the name in its place.
    pub(crate) fn set_disk(&mut self, name: &str, path: PathBuf) {
        if self.disks.get(name) != Some(&path) {
            self.disks.insert(name.to_string(), path);
            self.scans.remove(name);
            self.tag_set = None;
        }
    }

    /// Unmount a disk.
    pub(crate) fn remove_disk(&mut self, name: &str) {
        if self.disks.shift_remove(name).is_some() {
            self.scans.remove(name);
            self.tag_set = None;
        }
    }

    /// Check if a disk has the name, or if a template of a disk has it.
    pub(crate) fn has_disk(&self, name: &str) -> bool {
        self.disks.contains_key(name) || self.file(name).is_some_and(|path| path.is_file())
    }

    /// Create a template in memory, replacing the one with the name in its place.
    pub(crate) fn set_template(&mut self, name: &str, source: String) {
        let memory = Memory {
            source,
            tag: component_tag(name),
            template: RwLock::new(None),
        };
        let tag = memory.tag.clone();

        // A new name is the last one, so its tag is its own: the set of tags changes.
        if self
            .memory
            .insert(name.to_string(), Arc::new(memory))
            .is_none()
        {
            self.tag_set = None;
            Arc::make_mut(&mut self.memory_tags).insert(tag, name.to_string());
        }
    }

    /// Check if a template in memory has the name.
    pub(crate) fn has_template(&self, name: &str) -> bool {
        self.memory.contains_key(name)
    }

    /// Remove a template in memory.
    pub(crate) fn remove_template(&mut self, name: &str) {
        let Some(memory) = self.memory.shift_remove(name) else {
            return;
        };

        self.tag_set = None;

        if self.memory_tags.get(&memory.tag).map(String::as_str) == Some(name) {
            // The tag goes to the last template left with it, as Edge, or to none.
            let last = self
                .memory
                .iter()
                .rev()
                .find(|(_, other)| other.tag == memory.tag)
                .map(|(other, _)| other.clone());
            let memory_tags = Arc::make_mut(&mut self.memory_tags);

            match last {
                Some(other) => memory_tags.insert(memory.tag.clone(), other),
                None => memory_tags.remove(&memory.tag),
            };
        }
    }

    /// Give a tag to every template, replacing the one with the name, even one of Edge.
    pub(crate) fn set_tag(&mut self, name: &str, tag: TagOrigin) {
        self.tag_set = None;
        Arc::make_mut(&mut self.tags).insert(name.to_string(), tag);
    }

    /// Remove a tag, even one of Edge.
    pub(crate) fn remove_tag(&mut self, name: &str) {
        if self.tags.contains_key(name) {
            self.tag_set = None;
            Arc::make_mut(&mut self.tags).remove(name);
        }
    }

    /// The set of tags of the next renders.
    fn tag_set(&mut self) -> Arc<TagSet> {
        if let Some(tag_set) = &self.tag_set {
            return tag_set.clone();
        }

        let disks = self
            .disks
            .keys()
            .map(|disk| {
                let files = self
                    .scans
                    .get(disk)
                    .map(|(_, files)| files.clone())
                    .unwrap_or_default();

                (disk.clone(), files)
            })
            .collect();
        let tag_set = Arc::new(TagSet::new(
            self.tags.clone(),
            self.memory_tags.clone(),
            disks,
        ));

        self.tag_set = Some(tag_set.clone());

        tag_set
    }

    /// Give a property or a function to every template.
    pub(crate) fn set_global(&mut self, name: &str, global: Global) {
        Arc::make_mut(&mut self.globals).insert(name.to_string(), global);
    }

    /// Remove a property or a function.
    pub(crate) fn remove_global(&mut self, name: &str) {
        if self.globals.contains_key(name) {
            Arc::make_mut(&mut self.globals).remove(name);
        }
    }

    /// The properties and functions, as they are now.
    pub(crate) fn globals(&self) -> Arc<HashMap<String, Global>> {
        self.globals.clone()
    }

    /// The file of a name: `disk::path`, on the disk `default` without `::`, with `.edge`
    /// at the end. The path stays inside its disk: a name with `..`, or that starts at the
    /// root, has no file.
    fn file(&self, name: &str) -> Option<PathBuf> {
        let (disk, path) = name.split_once("::").unwrap_or(("default", name));
        let folder = self.disks.get(disk)?;
        // No `.` nor `..` part anywhere, between `/` or `\`: `components()` alone drops a
        // `.` in the middle.
        let parts = !path.starts_with(['/', '\\'])
            && path
                .split(['/', '\\'])
                .all(|part| part != "." && part != "..");
        let path = if path.ends_with(".edge") {
            path.to_string()
        } else {
            format!("{path}.edge")
        };
        let relative = StdPath::new(&path);
        let inside = relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)));

        (parts && inside).then(|| folder.join(relative))
    }
}

/// The set of tags of a render: the tags of Edge and of the application, and the
/// components. Out of production, the files of `components/` are listed again, as Edge does
/// for each render.
pub(crate) fn tags() -> Arc<TagSet> {
    let folders: Vec<(String, PathBuf)> = {
        let views = read();
        let folders: Vec<_> = views
            .disks
            .iter()
            .filter(|(disk, _)| !views.production || !views.scans.contains_key(*disk))
            .map(|(disk, folder)| (disk.clone(), folder.clone()))
            .collect();

        if folders.is_empty()
            && let Some(tag_set) = &views.tag_set
        {
            return tag_set.clone();
        }

        folders
    };
    let scans: Vec<_> = folders
        .into_iter()
        .map(|(disk, folder)| {
            let files = components(&folder);

            (disk, folder, files)
        })
        .collect();
    let changed = {
        let views = read();
        let changed = scans.iter().any(|(disk, folder, files)| {
            views.disks.get(disk) == Some(folder)
                && views.scans.get(disk).is_none_or(|(old, _)| old != files)
        });

        // The files are the same: most renders end here, without the lock to write.
        if !changed && let Some(tag_set) = &views.tag_set {
            return tag_set.clone();
        }

        changed
    };
    let mut views = write();

    if changed {
        for (disk, folder, files) in scans {
            // The disk may have changed while its files were listed.
            if views.disks.get(&disk) == Some(&folder)
                && views.scans.get(&disk).is_none_or(|(old, _)| *old != files)
            {
                let tags = Arc::new(disk_components(&files));

                views.scans.insert(disk, (files, tags));
                views.tag_set = None;
            }
        }
    }

    views.tag_set()
}

/// The files of `components/` of a folder of views, with their paths inside it without
/// `.edge`, sorted, as `form/input`. Links are not followed.
fn components(folder: &StdPath) -> Vec<String> {
    let mut files = Vec::new();
    let mut folders = vec![(folder.join("components"), String::new())];

    while let Some((folder, prefix)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };

        for entry in entries.flatten() {
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };
            let path = match prefix.is_empty() {
                true => name,
                false => format!("{prefix}/{name}"),
            };

            if kind.is_dir() {
                folders.push((entry.path(), path));
            } else if kind.is_file()
                && let Some(file) = path.strip_suffix(".edge")
            {
                files.push(file.to_string());
            }
        }
    }

    files.sort();
    files
}

/// Why a template could not be loaded.
pub(crate) enum Load {
    /// No template has the name.
    NotFound,
    /// The file is there but cannot be read.
    Read(ViewError),
    /// The template has a mistake.
    Template(TemplateError),
}

impl Load {
    /// The error of the render of a view of the name.
    pub(crate) fn into_error(self, name: &str) -> ViewError {
        match self {
            Load::NotFound => ViewError::NotFound {
                name: name.to_string(),
            },
            Load::Read(error) => error,
            Load::Template(error) => error.into(),
        }
    }
}

/// The text of the template of a name, and its name in the errors: one in memory, else the
/// file of a disk. It is read on each call, never compiled nor kept.
pub(crate) fn source(name: &str) -> Result<(String, String), Load> {
    let (memory, file) = {
        let views = read();

        (
            views.memory.get(name).map(|memory| memory.source.clone()),
            views.file(name),
        )
    };

    if let Some(source) = memory {
        return Ok((source, name.to_string()));
    }

    let Some(path) = file.filter(|path| path.is_file()) else {
        return Err(Load::NotFound);
    };

    Ok((
        read_file(&path).map_err(Load::Read)?,
        path.display().to_string(),
    ))
}

/// The template of a name, read with a set of tags: one in memory, else the file of a disk.
pub(crate) fn load(name: &str, tags: &TagSet) -> Result<Arc<Template>, Load> {
    let (memory, file, production) = {
        let views = read();

        (
            views.memory.get(name).cloned(),
            views.file(name),
            views.production,
        )
    };

    if let Some(memory) = memory {
        if let Some(template) = memory
            .template
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|template| template.tags == tags.version)
        {
            return Ok(template.clone());
        }

        let template = Arc::new(compile_with(&memory.source, name, tags).map_err(Load::Template)?);

        *memory
            .template
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(template.clone());

        return Ok(template);
    }

    let Some(path) = file else {
        return Err(Load::NotFound);
    };

    if production
        && let Some(read) = FILES
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&path)
            .filter(|read| read.template.tags == tags.version)
    {
        return Ok(read.template.clone());
    }

    let metadata = match std::fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return Err(Load::NotFound),
    };
    let stamp = (metadata.modified().ok(), metadata.len());

    if let Some(read) = FILES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&path)
        && read.stamp == stamp
        && read.template.tags == tags.version
    {
        return Ok(read.template.clone());
    }

    let source = read_file(&path).map_err(Load::Read)?;
    let template =
        Arc::new(compile_with(&source, &path.display().to_string(), tags).map_err(Load::Template)?);

    FILES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(
            path,
            Read {
                stamp,
                template: template.clone(),
            },
        );

    Ok(template)
}

/// The templates of `@include` and `@component`, found as the ones of `View::render()`,
/// read with the set of tags of the render.
pub(crate) struct Loader(pub(crate) Arc<TagSet>);

impl Partials for Loader {
    fn partial(&self, name: &str) -> Result<Arc<Template>, PartialError> {
        load(name, &self.0).map_err(|load| match load {
            Load::Template(error) => PartialError::Template(error),
            other => PartialError::Missing(other.into_error(name).to_string()),
        })
    }
}
