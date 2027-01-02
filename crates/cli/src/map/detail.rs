//! One thing of the project: what it uses, what uses it, and from where it starts.

use std::collections::HashSet;

use serde::Serialize;

use super::links::Links;
use super::routes::{Route, join};
use super::{Entry, Map, route_label};

/// How many functions a doubt names.
const DOUBTS: usize = 3;
/// How many functions deep the way goes. Each one may be asked by its name.
const DEPTH: usize = 6;

const NOTE: &str = "`in_total` and `reached_from` go to any depth. `uses` stops at 6.";

#[derive(Debug, Serialize)]
pub(super) struct Detail {
    name: String,
    /// What it is, when the name does not say it.
    kind: String,
    place: String,
    /// The middlewares of a route, in the order that they run.
    runs_before: Vec<String>,
    /// The tables, the services and the doubts of a closure.
    itself: Facts,
    /// The same, with everything that it uses, however deep.
    in_total: Total,
    uses: Vec<Node>,
    /// The functions that call it, with their places.
    used_by: Vec<String>,
    /// The routes, the commands and the providers that end up here.
    reached_from: Vec<String>,
    /// Who may use it too, when the code does not say the type.
    maybe_used_by: Vec<String>,
    /// The calls below it that were not followed.
    doubts: usize,
    /// Files that are not valid Rust now, so what they have is missing.
    unread: Vec<String>,
    /// What a program cannot guess from the names.
    note: &'static str,
}

/// A function in the way, with how far it is.
#[derive(Debug, Serialize)]
struct Node {
    depth: usize,
    name: String,
    place: String,
    /// What it uses is already above.
    is_repeated: bool,
    /// It uses others, which are too deep to show here.
    has_more: bool,
    #[serde(flatten)]
    facts: Facts,
}

/// Everything together. An empty list is an answer here: it does nothing of that kind.
#[derive(Debug, Default, Serialize)]
struct Total {
    reads: Vec<String>,
    changes: Vec<String>,
    calls_other_services: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
struct Facts {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reads: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changes: Vec<String>,
    /// The other services.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    calls: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    runs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_sure: Vec<String>,
    /// Calls with a common name, as `get()`, that are probably of a library.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_followed: Vec<String>,
}

impl Facts {
    fn new(map: &Map, links: &Links) -> Self {
        let tables = |changes: bool| {
            let tables = links.tables.iter().filter(move |(_, one)| **one == changes);

            tables.map(|(name, _)| name.clone()).collect()
        };
        let (common, unsure): (Vec<_>, Vec<_>) = links.unsure.iter().partition(|one| one.is_common);
        let not_followed = common
            .iter()
            .map(|one| format!("{} in line {}", one.what, one.line));
        let not_sure = unsure.iter().map(|one| {
            let names = one.maybe.iter().take(DOUBTS);
            let names: Vec<String> = names.map(|one| map.code.name(*one)).collect();
            let more = match one.maybe.len() {
                all if all > DOUBTS => format!(", or {} others", all - DOUBTS),
                _ => String::new(),
            };

            match names.is_empty() {
                true => format!("{} in line {} is not in the code", one.what, one.line),
                false => format!(
                    "{} in line {} may be {}{more}",
                    one.what,
                    one.line,
                    names.join(" or ")
                ),
            }
        });

        Self {
            reads: tables(false),
            changes: tables(true),
            calls: links.hosts.iter().cloned().collect(),
            runs: links.commands.iter().cloned().collect(),
            not_sure: not_sure.collect(),
            not_followed: not_followed.collect(),
        }
    }

    fn text(&self, space: &str) -> String {
        let lists = [
            ("reads", &self.reads),
            ("changes", &self.changes),
            ("calls", &self.calls),
            ("runs the command", &self.runs),
            ("not sure", &self.not_sure),
            ("not followed", &self.not_followed),
        ];
        let lists = lists.iter().filter(|(_, list)| !list.is_empty());

        lists
            .map(|(name, list)| format!("{space}{name}: {}\n", list.join(", ")))
            .collect()
    }
}

impl Detail {
    pub(super) fn text(&self) -> String {
        let kind = if self.kind.is_empty() {
            String::new()
        } else {
            format!("{} ", self.kind)
        };
        let mut text = format!("{kind}{}  {}\n", self.name, self.place);

        if !self.runs_before.is_empty() {
            text.push_str(&format!("  runs before: {}\n", self.runs_before.join(", ")));
        }

        text.push_str(&self.itself.text("  "));

        if self.kind != "table" {
            text.push_str(&self.total());
        }

        for node in &self.uses {
            let space = "  ".repeat(node.depth);
            let above = match (node.is_repeated, node.has_more) {
                (true, _) => "  (see above)",
                (_, true) => "  (uses more: ask for it)",
                _ => "",
            };

            text.push_str(&format!("{space}> {}  {}{above}\n", node.name, node.place));
            text.push_str(&node.facts.text(&format!("{space}    ")));
        }

        for (title, list) in [
            ("used by", &self.used_by),
            ("reached from, also through others", &self.reached_from),
            ("maybe used by", &self.maybe_used_by),
        ] {
            if !list.is_empty() {
                text.push_str(&format!("  {title}:\n"));
                text.extend(list.iter().map(|line| format!("    {line}\n")));
            }
        }

        text
    }
}

impl Detail {
    /// It also says what does not exist, or an agent opens the files to be sure.
    fn total(&self) -> String {
        let list = |names: &[String]| match names {
            [] => "nothing".to_string(),
            names => names.join(", "),
        };
        let doubts = match self.doubts + self.maybe_used_by.len() {
            0 => "nothing is in doubt: each call that it found was followed".to_string(),
            count => format!("{count} thing(s) in doubt, which are below"),
        };

        let doubts = match self.unread.as_slice() {
            [] => doubts,
            files => format!(
                "{doubts}\n    not read, invalid Rust now: {}",
                files.join(", ")
            ),
        };

        format!(
            "  in total, at any depth:\n    reads: {}\n    changes: {}\n    \
             calls other services: {}\n    {doubts}\n",
            list(&self.in_total.reads),
            list(&self.in_total.changes),
            list(&self.in_total.calls_other_services),
        )
    }
}

impl Map<'_> {
    /// Everything with exactly this name. A text that is only a part of a name has none.
    pub(super) fn details(&self, what: &str) -> Vec<Detail> {
        if what.is_empty() {
            return Vec::new();
        }

        let mut details: Vec<Detail> = self
            .routes
            .iter()
            .zip(&self.entries)
            .filter(|(route, _)| is_route(route, what))
            .map(|(route, entry)| self.of_route(route, entry))
            .collect();

        for (index, function) in self.code.functions.iter().enumerate() {
            let owner = function.owner.map(|owner| &self.code.types[owner]);
            let is_command = function.name == "handle"
                && owner.is_some_and(|owner| owner.alias.as_deref() == Some(what));

            if self.code.name(index) == what
                || owner.is_some_and(|owner| owner.name == what)
                || (owner.is_none() && function.name == what)
                || is_command
            {
                details.push(self.of_function(index));
            }
        }

        details.extend(self.of_table(what));
        details
    }

    fn of_route(&self, route: &Route, entry: &Entry) -> Detail {
        let mut uses = Vec::new();

        self.nodes(&entry.calls, 1, &mut HashSet::new(), &mut uses);

        Detail {
            name: route_label(route),
            kind: String::new(),
            place: format!("{}:{}", self.code.path(route.file), route.line),
            runs_before: self.runs_before(route),
            itself: Facts::new(self, &entry.links),
            in_total: self.total(&entry.links, &entry.calls),
            uses,
            used_by: Vec::new(),
            reached_from: Vec::new(),
            maybe_used_by: Vec::new(),
            doubts: self.doubts(&entry.links, &entry.calls),
            unread: self.files.unread.clone(),
            note: NOTE,
        }
    }

    fn runs_before(&self, route: &Route) -> Vec<String> {
        let all = self.globals.iter().filter(|_| route.method != "COMMAND");
        let all = all.map(|one| format!("{} (every request)", one.name));

        all.chain(route.middlewares.iter().cloned()).collect()
    }

    fn of_function(&self, index: usize) -> Detail {
        let function = &self.code.functions[index];
        let kind = function.owner.map(|owner| self.code.types[owner].kind);
        let links = &self.links[index];
        let mut uses = Vec::new();

        self.nodes(&self.next(links), 1, &mut HashSet::from([index]), &mut uses);

        Detail {
            name: self.code.name(index),
            kind: match kind {
                Some(kind) if kind != super::Kind::Other => kind.name(),
                _ => "function",
            }
            .to_string(),
            place: self.place(index),
            runs_before: Vec::new(),
            itself: Facts::new(self, links),
            in_total: self.total(links, &self.next(links)),
            uses,
            used_by: self.callers(&|links| self.next(links).contains(&index)),
            reached_from: self.starts(&HashSet::from([index]), &|_| false),
            maybe_used_by: self.maybe_callers(HashSet::from([index])),
            doubts: self.doubts(links, &self.next(links)),
            unread: self.files.unread.clone(),
            note: NOTE,
        }
    }

    fn of_table(&self, name: &str) -> Option<Detail> {
        let has = |links: &Links| links.tables.contains_key(name);
        let functions = 0..self.links.len();
        let users: HashSet<usize> = functions.filter(|index| has(&self.links[*index])).collect();
        let reached_from = self.starts(&users, &has);

        if users.is_empty() && reached_from.is_empty() {
            return None;
        }

        let mut used_by: Vec<String> = Vec::new();

        for (verb, changes) in [("changes it", true), ("reads it", false)] {
            let mut list = self.callers(&|links| links.tables.get(name) == Some(&changes));

            list.iter_mut()
                .for_each(|one| one.push_str(&format!("  {verb}")));
            used_by.append(&mut list);
        }

        Some(Detail {
            name: name.to_string(),
            kind: "table".to_string(),
            place: String::new(),
            runs_before: Vec::new(),
            itself: Facts::default(),
            in_total: Total::default(),
            uses: Vec::new(),
            used_by,
            reached_from,
            maybe_used_by: self.maybe_callers(users),
            doubts: 0,
            unread: self.files.unread.clone(),
            note: NOTE,
        })
    }

    fn doubts(&self, links: &Links, calls: &[usize]) -> usize {
        let below = self.reach(calls);
        let below = below.iter().map(|one| self.links[*one].unsure.len());

        links.unsure.len() + below.sum::<usize>()
    }

    /// Who may call one of these functions, or one that calls them.
    fn maybe_callers(&self, mut functions: HashSet<usize>) -> Vec<String> {
        let mut size = 0;

        while size < functions.len() {
            size = functions.len();

            for (index, links) in self.links.iter().enumerate() {
                if self.next(links).iter().any(|one| functions.contains(one)) {
                    functions.insert(index);
                }
            }
        }

        let may = |links: &Links| {
            let mut all = links.unsure.iter().flat_map(|one| &one.maybe);

            all.any(|one| functions.contains(one))
        };
        let entries = self.entries.iter().filter(|entry| may(&entry.links));
        let mut found = self.callers(&may);

        found.extend(entries.map(|entry| entry.label.clone()));
        found
    }

    /// What these functions do together, without the doubts, which each one shows.
    fn total(&self, links: &Links, calls: &[usize]) -> Total {
        let mut total = links.clone();

        for function in self.reach(calls) {
            total.add(&self.links[function]);
        }

        let facts = Facts::new(self, &total);

        Total {
            reads: facts.reads,
            changes: facts.changes,
            calls_other_services: facts.calls,
        }
    }

    fn nodes(
        &self,
        functions: &[usize],
        depth: usize,
        seen: &mut HashSet<usize>,
        nodes: &mut Vec<Node>,
    ) {
        for index in functions {
            let is_repeated = !seen.insert(*index);
            let links = &self.links[*index];
            let next = self.next(links);

            nodes.push(Node {
                has_more: depth == DEPTH && !next.is_empty(),
                depth,
                name: self.code.name(*index),
                place: self.place(*index),
                is_repeated,
                facts: if is_repeated {
                    Facts::default()
                } else {
                    Facts::new(self, links)
                },
            });

            if !is_repeated && depth < DEPTH {
                self.nodes(&next, depth + 1, seen, nodes);
            }
        }
    }

    fn callers(&self, uses: &dyn Fn(&Links) -> bool) -> Vec<String> {
        let all = self.links.iter().enumerate();
        let found = all.filter(|(_, links)| uses(links));

        found
            .map(|(index, _)| format!("{}  {}", self.code.name(index), self.place(index)))
            .collect()
    }

    /// The entries that end up in one of these functions.
    fn starts(&self, functions: &HashSet<usize>, itself: &dyn Fn(&Links) -> bool) -> Vec<String> {
        let found = self.entries.iter().filter(|entry| {
            itself(&entry.links) || !self.reach(&entry.calls).is_disjoint(functions)
        });

        found.map(|entry| entry.label.clone()).collect()
    }
}

/// `GET /orders/:id`, `/orders/:id` and `/orders/:order_id` are the same route.
fn is_route(route: &Route, what: &str) -> bool {
    if route.method == "COMMAND" {
        return route.path == what;
    }

    let (method, path) = what.split_once(' ').unwrap_or(("", what));

    if !path.starts_with('/') {
        return false;
    }

    let shape = |path: &str| {
        let path = join("", path);
        let parts = path.split('/').map(|part| {
            if part.starts_with(':') {
                ":".to_string()
            } else {
                part.to_string()
            }
        });

        parts.collect::<Vec<_>>()
    };
    let mut methods = route.method.split(", ");
    let is_method = method.is_empty() || methods.any(|one| one.eq_ignore_ascii_case(method));

    is_method && shape(&route.path) == shape(path)
}
