//! `athenna map`: where each thing of a project is and what depends on what, without opening
//! the files. It only reads the code, so it costs nothing and needs no compilation.

mod calls;
mod code;
mod detail;
mod global;
mod links;
mod overview;
mod reader;
mod routes;
mod sql;
#[cfg(test)]
mod tests;
mod tokens;
mod types;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::Path;

use athenna_artisan::prelude::*;
use athenna_common::prelude::*;

use crate::lint::{Project, Source, collect, relative};
use code::{Code, Kind};
use detail::Detail;
use global::Global;
use links::Links;
use overview::Overview;
use routes::Route;

/// Show the routes, the services and the docs of the project, or what depends on one of them.
#[command("map")]
pub struct MapCommand {
    /// A route, as `GET /orders/:id`, a function, as `Orders::find`, a type, a table, a
    /// command, or any text to look for. Without it, the whole project.
    #[argument]
    what: Vec<String>,

    /// Write it as JSON, for a program.
    #[opt]
    json: bool,
}

impl Command for MapCommand {
    async fn handle(&mut self) -> Result<()> {
        let project = Project::find(&env::current_dir()?)?;
        let files = Files::read(&project)?;
        let map = Map::new(&files);
        let what = self.what.join(" ");
        let (text, json) = map.show(what.trim())?;

        if self.json {
            println!("{}", serde_json::to_string_pretty(&json)?);
        } else {
            print!("{text}");
        }

        Ok(())
    }
}

/// The files of the project, before anything is understood.
struct Files {
    sources: Vec<Source>,
    /// Each page of `docs`, with its title.
    docs: Vec<(String, String)>,
    /// Files that are not valid Rust, whose content is missing in the map.
    unread: Vec<String>,
}

impl Files {
    fn read(project: &Project) -> Result<Self> {
        let mut paths = Vec::new();
        let mut files = Self {
            sources: Vec::new(),
            docs: Vec::new(),
            unread: Vec::new(),
        };

        for package in &project.packages {
            collect(&package.folder.join("src"), &mut paths)?;
        }

        paths.sort();
        paths.dedup();

        for path in paths {
            let name = relative(&path, &project.root);

            // While somebody edits, one file is often broken. The others still help.
            match Source::parse(name.clone(), &fs::read_to_string(&path)?) {
                Ok(source) if !source.is_test() => files.sources.push(source),
                Ok(_) => {}
                Err(_) => files.unread.push(name),
            }
        }

        pages(&project.root.join("docs"), &project.root, &mut files.docs)?;
        files.docs.sort();
        Ok(files)
    }
}

fn pages(folder: &Path, root: &Path, docs: &mut Vec<(String, String)>) -> Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(folder)? {
        let path = entry?.path();

        if path.is_dir() {
            pages(&path, root, docs)?;
        } else if path.extension().is_some_and(|extension| extension == "md") {
            let text = fs::read_to_string(&path)?;
            let title = text.lines().find_map(|line| line.strip_prefix("# "));

            docs.push((
                relative(&path, root),
                title.unwrap_or_default().trim().to_string(),
            ));
        }
    }

    Ok(())
}

/// Something that starts the code from outside: a route, a command or a provider.
struct Entry {
    label: String,
    /// The functions that it runs first.
    calls: Vec<usize>,
    /// What a closure does by itself.
    links: Links,
}

struct Map<'a> {
    files: &'a Files,
    code: Code<'a>,
    /// The ones of each function, with the same index.
    links: Vec<Links>,
    routes: Vec<Route>,
    /// The middlewares that every request runs.
    globals: Vec<Global>,
    entries: Vec<Entry>,
}

impl<'a> Map<'a> {
    fn new(files: &'a Files) -> Self {
        let code = Code::read(&files.sources);
        let functions = code.functions.iter();
        let links = functions
            .map(|one| calls::of_function(&code, one))
            .collect();
        let routes = routes::read(&code);
        let globals = global::read(&code);
        let mut map = Self {
            files,
            code,
            links,
            routes,
            globals,
            entries: Vec::new(),
        };

        map.entries = map.entries();
        map
    }

    fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();

        for route in &self.routes {
            let mut links = Links::default();

            if route.method != "COMMAND" {
                for global in &self.globals {
                    links.add(&global.links);
                    links.unsure.extend(global.links.unsure.iter().cloned());
                }
            }

            links.calls.extend(self.guards(route));
            links.add(&route.links);
            links.unsure.extend(route.links.unsure.iter().cloned());
            entries.push(Entry {
                label: route_label(route),
                calls: links.calls.clone(),
                links,
            });
        }

        for one in &self.code.types {
            let label = match one.kind {
                Kind::Command => format!("command {}", one.alias.as_ref().unwrap_or(&one.name)),
                Kind::Provider => format!("provider {}", one.name),
                _ => continue,
            };
            let starts = ["handle", "boot", "shutdown"];
            let calls = starts
                .iter()
                .filter_map(|name| one.functions.get(*name).copied());

            entries.push(Entry {
                label,
                calls: calls.collect(),
                links: Links::default(),
            });
        }

        entries
    }

    /// The functions of the middlewares of a route, when they are of the project.
    fn guards(&self, route: &Route) -> Vec<usize> {
        let find = |name: &String| {
            let owner = self.code.types.iter().position(|one| {
                one.kind == Kind::Middleware
                    && (one.alias.as_ref() == Some(name) || one.name == *name)
            });

            match owner {
                Some(owner) => global::handler(&self.code, owner),
                None => self.code.find_function(name, None, route.file),
            }
        };

        route.middlewares.iter().filter_map(find).collect()
    }

    /// The functions that these ones run, and the ones after them.
    fn reach(&self, from: &[usize]) -> HashSet<usize> {
        let mut found = HashSet::new();
        let mut next = from.to_vec();

        while let Some(function) = next.pop() {
            if found.insert(function) {
                next.extend(self.next(&self.links[function]));
            }
        }

        found
    }

    /// The functions that come after, also through a command that the code runs.
    fn next(&self, links: &Links) -> Vec<usize> {
        let commands = links.commands.iter().filter_map(|name| {
            let types = &self.code.types;
            let command = types.iter().find(|one| one.alias.as_ref() == Some(name))?;

            command.functions.get("handle").copied()
        });

        links.calls.iter().copied().chain(commands).collect()
    }

    /// The text and the JSON of what somebody asked.
    fn show(&self, what: &str) -> Result<(String, serde_json::Value)> {
        let details = self.details(what);

        if !details.is_empty() {
            let text: Vec<String> = details.iter().map(Detail::text).collect();

            return Ok((text.join("\n"), serde_json::to_value(&details)?));
        }

        let mut overview = Overview::new(self);

        if !what.is_empty() {
            overview.keep(what);
        }

        if overview.is_empty() {
            let message = match what {
                "" => "This project has no code in `src` yet.".to_string(),
                what => {
                    format!("Nothing has `{what}`. Run `athenna map` to see the whole project.")
                }
            };

            return Err(Exception::new(message).code("E_SIMPLE_CLI"));
        }

        Ok((overview.text(what), serde_json::to_value(&overview)?))
    }

    fn place(&self, function: usize) -> String {
        let function = &self.code.functions[function];

        format!("{}:{}", self.code.path(function.file), function.line)
    }
}

/// `GET /orders/:id`, or `command orders:close`.
fn route_label(route: &Route) -> String {
    if route.method == "COMMAND" {
        return format!("command {}", route.path);
    }

    format!("{} {}", route.method, route.path)
}
