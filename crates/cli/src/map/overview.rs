//! The whole project in one screen: one short line for each thing.

use std::collections::BTreeSet;

use serde::Serialize;

use super::code::Kind;
use super::{Map, route_label};

/// How many of the other files are shown without a text to look for.
const FILES: usize = 60;

#[derive(Debug, Serialize)]
pub(super) struct Overview {
    routes: Vec<RouteLine>,
    /// The middlewares that run in all of them, in the order that they run.
    every_request: Vec<String>,
    commands: Vec<Line>,
    services: Vec<Line>,
    controllers: Vec<Line>,
    middlewares: Vec<Line>,
    providers: Vec<Line>,
    tables: Vec<String>,
    other_files: Vec<Line>,
    docs: Vec<Line>,
    /// What the code does not say for sure, and the files that were not read.
    not_sure: Vec<String>,
}

#[derive(Debug, Serialize)]
struct RouteLine {
    method: String,
    path: String,
    handler: String,
    middlewares: Vec<String>,
    place: String,
}

/// A name, what it has, and where it is.
#[derive(Debug, Serialize)]
struct Line {
    name: String,
    has: Vec<String>,
    place: String,
}

impl Line {
    fn text(&self) -> String {
        let has = if self.has.is_empty() {
            String::new()
        } else {
            format!(": {}", self.has.join(", "))
        };
        let place = if self.place.is_empty() {
            String::new()
        } else {
            format!("  {}", self.place)
        };

        format!("  {}{has}{place}\n", self.name)
    }
}

impl RouteLine {
    fn text(&self) -> String {
        let guards = if self.middlewares.is_empty() {
            String::new()
        } else {
            format!("  [{}]", self.middlewares.join(", "))
        };

        format!(
            "  {} {} > {}{guards}  {}\n",
            self.method, self.path, self.handler, self.place
        )
    }
}

impl Overview {
    pub(super) fn new(map: &Map) -> Self {
        let (small, routes): (Vec<_>, Vec<_>) = map
            .routes
            .iter()
            .partition(|route| route.method == "COMMAND");
        let routes = routes.into_iter().map(|route| RouteLine {
            method: route.method.clone(),
            path: route.path.clone(),
            handler: route.handler.clone(),
            middlewares: route.middlewares.clone(),
            place: match route.links.calls.first() {
                Some(function) if route.handler != "closure" => map.place(*function),
                _ => format!("{}:{}", map.code.path(route.file), route.line),
            },
        });
        let mut commands = lines(map, Kind::Command);

        commands.extend(small.into_iter().map(|route| Line {
            name: route.path.clone(),
            has: Vec::new(),
            place: format!("{}:{}", map.code.path(route.file), route.line),
        }));

        let all = map
            .links
            .iter()
            .chain(map.entries.iter().map(|entry| &entry.links));
        let tables: BTreeSet<String> = all.flat_map(|links| links.tables.keys().cloned()).collect();

        Self {
            routes: routes.collect(),
            every_request: map.globals.iter().map(|one| one.name.clone()).collect(),
            commands,
            services: lines(map, Kind::Service),
            controllers: lines(map, Kind::Controller),
            middlewares: lines(map, Kind::Middleware),
            providers: lines(map, Kind::Provider),
            tables: tables.into_iter().collect(),
            other_files: other_files(map),
            docs: map
                .files
                .docs
                .iter()
                .map(|(path, title)| Line {
                    name: path.clone(),
                    has: std::iter::once(title.clone())
                        .filter(|title| !title.is_empty())
                        .collect(),
                    place: String::new(),
                })
                .collect(),
            not_sure: not_sure(map),
        }
    }

    /// Keep only the lines with the text.
    pub(super) fn keep(&mut self, what: &str) {
        let what = what.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&what);

        self.routes.retain(|route| has(&route.text()));
        self.tables.retain(|table| has(table));
        self.not_sure.clear();

        for list in [
            &mut self.commands,
            &mut self.services,
            &mut self.controllers,
            &mut self.middlewares,
            &mut self.providers,
            &mut self.other_files,
            &mut self.docs,
        ] {
            list.retain(|line| has(&line.text()));
        }
    }

    fn lists(&self) -> [(&str, &Vec<Line>); 7] {
        [
            ("COMMANDS", &self.commands),
            ("SERVICES", &self.services),
            ("CONTROLLERS", &self.controllers),
            ("MIDDLEWARES", &self.middlewares),
            ("PROVIDERS", &self.providers),
            ("OTHER FILES", &self.other_files),
            ("DOCS", &self.docs),
        ]
    }

    pub(super) fn is_empty(&self) -> bool {
        self.routes.is_empty()
            && self.tables.is_empty()
            && self.lists().iter().all(|(_, lines)| lines.is_empty())
    }

    pub(super) fn text(&self, what: &str) -> String {
        let mut text = String::new();

        if !self.routes.is_empty() {
            text.push_str("ROUTES\n");
            text.extend(self.routes.iter().map(RouteLine::text));
        }

        if !self.every_request.is_empty() && !self.routes.is_empty() {
            let names = self.every_request.join(", ");

            text.push_str(&format!("  every request runs before: {names}\n"));
        }

        for (title, lines) in self.lists() {
            // The routes already show the controllers.
            if lines.is_empty() || (title == "CONTROLLERS" && what.is_empty()) {
                continue;
            }

            let shown = if what.is_empty() && title == "OTHER FILES" {
                FILES
            } else {
                lines.len()
            };

            text.push_str(&format!("{title}\n"));
            text.extend(lines.iter().take(shown).map(Line::text));

            if lines.len() > shown {
                let more = lines.len() - shown;

                text.push_str(&format!(
                    "  and {more} more: `athenna map <text>` finds them\n"
                ));
            }
        }

        if !self.tables.is_empty() {
            text.push_str(&format!("TABLES\n  {}\n", self.tables.join(", ")));
        }

        if !self.not_sure.is_empty() {
            text.push_str("NOT SURE\n");
            text.extend(self.not_sure.iter().map(|line| format!("  {line}\n")));
        }

        text.push_str(
            "\nWhat one uses and what uses it: `athenna map GET /path`, `athenna map Type::function`, \
             or a type, a table or a command.\n",
        );
        text
    }
}

fn lines(map: &Map, kind: Kind) -> Vec<Line> {
    let types = map.code.types.iter().filter(|one| one.kind == kind);

    types
        .map(|one| {
            let mut functions: Vec<(&String, &usize)> = one.functions.iter().collect();

            functions.sort_by_key(|(_, index)| **index);

            let has = match &one.alias {
                Some(_) => vec![one.name.clone()],
                None if kind == Kind::Provider => Vec::new(),
                None => functions
                    .into_iter()
                    .map(|(name, _)| name.clone())
                    .collect(),
            };

            Line {
                name: one.alias.clone().unwrap_or_else(|| one.name.clone()),
                has,
                place: format!("{}:{}", map.code.path(one.file), one.line),
            }
        })
        .collect()
}

/// The files with nothing that the other lists show, with their types and functions.
fn other_files(map: &Map) -> Vec<Line> {
    let mut lines = Vec::new();

    for file in 0..map.code.files.len() {
        let types = map.code.types.iter().filter(|one| one.file == file);
        let functions = map.code.functions.iter();
        let functions = functions.filter(|one| one.file == file && one.owner.is_none());

        if types.clone().any(|one| one.kind != Kind::Other) {
            continue;
        }

        let names = types.map(|one| one.name.clone()).chain(
            functions
                .filter(|one| !one.is_routes)
                .map(|one| one.name.clone()),
        );
        let has: Vec<String> = names.collect();

        if !has.is_empty() {
            lines.push(Line {
                name: map.code.path(file).to_string(),
                has,
                place: String::new(),
            });
        }
    }

    lines
}

fn not_sure(map: &Map) -> Vec<String> {
    let mut lines = Vec::new();
    let built = map.routes.iter().filter(|route| route.is_built());

    lines.extend(built.map(|route| {
        format!(
            "the code builds the path of `{}`, in {}:{}",
            route_label(route),
            map.code.path(route.file),
            route.line
        )
    }));

    let calls: usize = map.links.iter().map(|links| links.unsure.len()).sum();

    if calls > 0 {
        lines.push(format!(
            "{calls} thing(s) that the code does not say, as the type of a call: each function shows its own"
        ));
    }

    let unread = map.files.unread.iter();

    lines.extend(unread.map(|path| format!("{path} was not read: it is not valid Rust now")));
    lines
}
