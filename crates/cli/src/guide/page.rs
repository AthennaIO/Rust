//! A page of the guide, read in parts, so an agent only pays for the section it needs.

/// A page, as `http/routing`.
pub(crate) struct Page {
    pub(crate) name: String,
    lines: Vec<String>,
    headings: Vec<Heading>,
}

struct Heading {
    level: usize,
    title: String,
    /// The name of the section in a link, as `named-routes`.
    slug: String,
    line: usize,
}

impl Page {
    pub(crate) fn new(package: &str, file: &str, text: &str) -> Self {
        let mut lines = Vec::new();
        let mut headings = Vec::new();
        let mut in_code = false;

        for line in text.lines() {
            if line.starts_with("```") {
                in_code = !in_code;
                // `rust no_run` only matters to who compiles the examples.
                let language = line.split([' ', ',']).next().unwrap_or_default();

                lines.push(language.to_string());
                continue;
            }

            if in_code {
                lines.extend(shown(line));
                continue;
            }

            if let Some(heading) = Heading::read(line, lines.len()) {
                headings.push(heading);
            }

            lines.push(with_page_links(line, package));
        }

        Self {
            name: format!("{package}/{file}"),
            lines,
            headings,
        }
    }

    pub(crate) fn title(&self) -> &str {
        self.headings.first().map_or("", |heading| &heading.title)
    }

    pub(crate) fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// What is before the menu, which is the `TL;DR`, and the sections.
    pub(crate) fn summary(&self) -> String {
        let first = self
            .headings
            .get(1)
            .map_or(self.lines.len(), |heading| heading.line);
        let top: Vec<&str> = self.lines[..first]
            .iter()
            .map(String::as_str)
            .filter(|line| !line.trim_start().starts_with("- ["))
            .collect();

        format!(
            "{}\n\n{}\nRead one with `athenna guide {}#{}`, or the whole page with `--all`.",
            top.join("\n").trim_end(),
            self.menu(),
            self.name,
            self.headings
                .get(1)
                .map_or("introduction", |heading| &heading.slug)
        )
    }

    /// The names of the sections, one in each line.
    pub(crate) fn menu(&self) -> String {
        let sections = self.headings.iter().skip(1);

        sections
            .map(|heading| {
                let space = "  ".repeat(heading.level.saturating_sub(2));

                format!("{space}#{}\n", heading.slug)
            })
            .collect()
    }

    /// A section with the ones inside it.
    pub(crate) fn section(&self, slug: &str) -> Option<String> {
        let index = self
            .headings
            .iter()
            .position(|heading| heading.slug == slug)?;
        let heading = &self.headings[index];
        let end = self.headings[index + 1..]
            .iter()
            .find(|next| next.level <= heading.level)
            .map_or(self.lines.len(), |next| next.line);

        Some(self.lines[heading.line..end].join("\n"))
    }

    /// The sections with all the words, and how many of the words are in the title.
    pub(crate) fn search(&self, words: &[String]) -> Vec<(usize, String)> {
        let ends = self.headings.iter().skip(1).map(|heading| heading.line);
        let ends = ends.chain([self.lines.len()]);

        self.headings
            .iter()
            .zip(ends)
            .skip(1)
            .filter_map(|(heading, end)| {
                let title = format!("{} {}", self.title(), heading.title).to_lowercase();
                let text = self.lines[heading.line..end].join("\n").to_lowercase();
                let has_all = words
                    .iter()
                    .all(|word| text.contains(word) || title.contains(word));
                let points = words.iter().filter(|word| title.contains(*word)).count();

                has_all.then(|| (points, format!("{}#{}", self.name, heading.slug)))
            })
            .collect()
    }
}

impl Heading {
    fn read(line: &str, number: usize) -> Option<Self> {
        let level = line.bytes().take_while(|byte| *byte == b'#').count();
        let title = line[level..].strip_prefix(' ')?;

        (1..=6).contains(&level).then(|| Self {
            level,
            title: title.replace('`', ""),
            slug: slug(title),
            line: number,
        })
    }
}

/// The link that GitHub gives to a title.
fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_'))
        .map(|char| if char == ' ' { '-' } else { char })
        .collect()
}

/// A line of an example, without the ones that the docs of Rust compile and do not show.
fn shown(line: &str) -> Option<String> {
    let start = line.trim_start();

    if start == "#" || start.starts_with("# ") {
        return None;
    }

    Some(match start.strip_prefix("##") {
        Some(rest) => format!("#{rest}"),
        None => line.to_string(),
    })
}

/// Turn a link to a file, as `../../cache/guide/cache.md#redis`, into the name that
/// `athenna guide` takes, as `cache/cache#redis`.
fn with_page_links(line: &str, package: &str) -> String {
    let mut parts = line.split("](");
    let mut text = parts.next().unwrap_or_default().to_string();

    for part in parts {
        text.push_str("](");

        let (target, rest) = part.split_once(')').unwrap_or((part, ""));

        match page_of(target, package) {
            Some(page) => text.push_str(&page),
            None => text.push_str(target),
        }

        if part.contains(')') {
            text.push(')');
        }

        text.push_str(rest);
    }

    text
}

fn page_of(target: &str, package: &str) -> Option<String> {
    let (path, section) = target.split_once(".md")?;

    if target.contains("://") {
        return None;
    }

    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let package = folder
        .strip_suffix("/guide")
        .and_then(|folder| folder.rsplit('/').next())
        .unwrap_or(package);

    Some(format!("{package}/{file}{section}"))
}
