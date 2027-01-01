//! The open pull request of the branch and its comments, with `gh`. Only `Pull::write()`
//! sends something.

use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use athenna_common::prelude::*;
use serde_json::Value;

use super::change;

/// How much of one comment the reviewer gets.
const BODY: usize = 4_000;
const QUERY: &str = "query($owner:String!,$repo:String!,$number:Int!,$after:String){\
    repository(owner:$owner,name:$repo){pullRequest(number:$number){author{login} \
    reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor} nodes{isResolved \
    isOutdated path line originalLine comments(first:50){nodes{author{login __typename} body url}}}} \
    reviews(last:50){nodes{author{login __typename} body url}} \
    comments(last:50){nodes{author{login __typename} body url isMinimized}}}}}";

pub(super) struct Pull {
    pub(super) number: u64,
    pub(super) url: String,
    pub(super) title: String,
    pub(super) body: String,
    /// The branch that receives it.
    pub(super) base: String,
    /// The last commit that GitHub has.
    pub(super) head: String,
    pub(super) is_open: bool,
    pub(super) comments: Vec<Comment>,
    /// The ones marked as resolved, and the ones of who opened it. Nobody has to check them
    /// again, but they were said.
    pub(super) closed: Vec<Comment>,
}

/// A comment that is still open, with the answers that it received.
#[derive(Debug, PartialEq)]
pub(super) struct Comment {
    pub(super) author: String,
    pub(super) is_bot: bool,
    pub(super) file: String,
    pub(super) line: u64,
    /// The code of the line changed after the comment.
    pub(super) is_outdated: bool,
    pub(super) text: String,
    pub(super) url: String,
}

/// The pull request of the branch, or the one with the number. The error says why the
/// comments were not read, and the review goes on without them.
pub(super) fn read(root: &Path, number: Option<u64>) -> Result<Pull, String> {
    let fields = "number,url,title,body,baseRefName,headRefOid,state";
    let mut arguments = vec!["pr", "view"];
    let text = number.map(|number| number.to_string());

    arguments.extend(text.as_deref());
    arguments.extend(["--json", fields]);

    let view = gh(root, &arguments, None)?;
    let field = |name: &str| view[name].as_str().unwrap_or_default().to_string();

    if number.is_none() && field("state") != "OPEN" {
        return Err("the pull request of this branch is closed".to_string());
    }

    let mut pull = Pull {
        number: view["number"].as_u64().unwrap_or_default(),
        url: field("url"),
        title: field("title"),
        body: clean(&field("body")),
        base: field("baseRefName"),
        head: field("headRefOid"),
        is_open: field("state") == "OPEN",
        comments: Vec::new(),
        closed: Vec::new(),
    };

    (pull.comments, pull.closed) = comments(root, &pull)?;
    Ok(pull)
}

impl Pull {
    /// The server, the owner and the name, from `https://github.com/owner/repo/pull/7`.
    fn place(&self) -> Result<[&str; 3], String> {
        let parts: Vec<&str> = self.url.split('/').collect();

        match parts[..] {
            [_, _, host, owner, repo, ..] => Ok([host, owner, repo]),
            _ => Err(format!("the address `{}` is not of GitHub", self.url)),
        }
    }

    fn api(&self, root: &Path, path: &str, input: Option<&Value>) -> Result<Value, String> {
        let [host, ..] = self.place()?;
        let mut arguments = vec!["api", "--hostname", host, path];

        if input.is_some() {
            arguments.extend(["--method", "POST", "--input", "-"]);
        }

        gh(root, &arguments, input)
    }

    /// Whether anybody can read it. When GitHub does not say, it is the careful answer.
    pub(super) fn is_public(&self, root: &Path) -> bool {
        let answer = self
            .place()
            .and_then(|[_, owner, repo]| self.api(root, &format!("repos/{owner}/{repo}"), None));

        !answer.is_ok_and(|repository| repository["private"] == true)
    }

    /// The name of the person in GitHub.
    pub(super) fn reader(&self, root: &Path) -> Result<String, String> {
        let user = self.api(root, "user", None)?;

        user["login"]
            .as_str()
            .map(ToString::to_string)
            .ok_or_else(|| "GitHub did not say who you are".to_string())
    }

    /// The lines that take a comment: the ones that changed, and the few around them.
    pub(super) fn lines(&self, root: &Path) -> Result<HashSet<(String, usize)>, String> {
        let [_, owner, repo] = self.place()?;
        let number = self.number;
        let prefix = change::git(root, &["rev-parse", "--show-prefix"])
            .map_err(|error| error.to_string())?;
        let mut lines = HashSet::new();

        // GitHub gives at most 3,000 files.
        for page in 1..=30 {
            let path =
                format!("repos/{owner}/{repo}/pulls/{number}/files?per_page=100&page={page}");
            let answer = self.api(root, &path, None)?;
            let files = answer.as_array().ok_or("GitHub did not give the files")?;

            for file in files {
                let name = file["filename"].as_str().unwrap_or_default();
                let patch = file["patch"].as_str().unwrap_or_default();

                // The project may be a folder of the repository.
                if let Some(name) = name.strip_prefix(prefix.trim()) {
                    let shown = change::shown_lines(patch);

                    lines.extend(shown.into_iter().map(|line| (name.to_string(), line)));
                }
            }

            if files.len() < 100 {
                break;
            }
        }

        Ok(lines)
    }

    /// Send one review with its comments, and return its address. GitHub takes all or nothing.
    pub(super) fn write(&self, root: &Path, review: &Value) -> Result<String, String> {
        let [_, owner, repo] = self.place()?;
        let prefix = change::git(root, &["rev-parse", "--show-prefix"])
            .map_err(|error| error.to_string())?;
        let mut review = review.clone();

        for comment in review["comments"].as_array_mut().into_iter().flatten() {
            let path = comment["path"].as_str().unwrap_or_default();

            comment["path"] = format!("{}{path}", prefix.trim()).into();
        }

        let path = format!("repos/{owner}/{repo}/pulls/{}/reviews", self.number);
        let answer = self.api(root, &path, Some(&review))?;

        Ok(answer["html_url"].as_str().unwrap_or(&self.url).to_string())
    }
}

/// The comments that are open, and the closed ones.
fn comments(root: &Path, pull: &Pull) -> Result<(Vec<Comment>, Vec<Comment>), String> {
    let [host, owner, repo] = pull.place()?;
    let variables = [
        format!("owner={owner}"),
        format!("repo={repo}"),
        format!("query={QUERY}"),
    ];
    let number = format!("number={}", pull.number);
    let mut open = Vec::new();
    let mut closed = Vec::new();
    let mut after: Option<String> = None;

    loop {
        let mut arguments = vec!["api", "graphql", "--hostname", host, "-F", &number];

        for variable in &variables {
            arguments.extend(["-f", variable]);
        }

        if let Some(after) = &after {
            arguments.extend(["-f", after]);
        }

        let answer = gh(root, &arguments, None)?;
        let data = &answer["data"]["repository"]["pullRequest"];

        // The comments without a line come whole in each page of the ones with a line.
        open.extend(from_threads(data, false));
        closed.extend(from_threads(data, true));

        let page = &data["reviewThreads"]["pageInfo"];

        match page["endCursor"].as_str() {
            Some(cursor) if page["hasNextPage"] == true => after = Some(format!("after={cursor}")),
            _ => {
                open.extend(from_page(data, false));
                closed.extend(from_page(data, true));

                return Ok((open, closed));
            }
        }
    }
}

/// The comments on a line: the ones that somebody marked as resolved, or the others.
pub(super) fn from_threads(data: &Value, is_resolved: bool) -> Vec<Comment> {
    let threads = list(&data["reviewThreads"]);

    threads
        .filter(|thread| (thread["isResolved"] == true) == is_resolved)
        .filter_map(|thread| {
            let mut answers = list(&thread["comments"]);
            let first = answers.next()?;
            let line = thread["line"].as_u64().or(thread["originalLine"].as_u64());
            let mut comment = Comment::new(first);

            for answer in answers {
                let answer = Comment::new(answer);

                comment
                    .text
                    .push_str(&format!("\n\n{} answered: {}", answer.author, answer.text));
            }

            Some(Comment {
                file: thread["path"].as_str().unwrap_or_default().to_string(),
                line: line.unwrap_or_default(),
                is_outdated: thread["isOutdated"] == true,
                ..comment
            })
        })
        .filter(|comment| !comment.text.is_empty())
        .collect()
}

/// The comments about the whole pull request, and the text of each review: the ones of who
/// opened it, or of the others.
pub(super) fn from_page(data: &Value, is_author: bool) -> Vec<Comment> {
    let author = &data["author"]["login"];

    list(&data["reviews"])
        .chain(list(&data["comments"]))
        .filter(|comment| {
            comment["isMinimized"] != true && (comment["author"]["login"] == *author) == is_author
        })
        .map(Comment::new)
        .filter(|comment| !comment.text.is_empty())
        .collect()
}

impl Comment {
    fn new(value: &Value) -> Self {
        let text = |name: &str| value[name].as_str().unwrap_or_default();

        Self {
            // The account of somebody who left GitHub has no name.
            author: value["author"]["login"]
                .as_str()
                .unwrap_or("ghost")
                .to_string(),
            is_bot: value["author"]["__typename"] == "Bot",
            file: String::new(),
            line: 0,
            is_outdated: false,
            text: clean(text("body")),
            url: text("url").to_string(),
        }
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value["nodes"].as_array().into_iter().flatten()
}

/// The text without what only the page of GitHub needs: hidden comments, images and boxes.
pub(super) fn clean(text: &str) -> String {
    const TAGS: [&str; 14] = [
        "picture",
        "source",
        "img",
        "details",
        "summary",
        "dl",
        "dd",
        "dt",
        "sub",
        "sup",
        "br",
        "blockquote",
        "a",
        "p",
    ];
    let mut shown = String::new();
    let mut rest = text;

    while let Some(start) = rest.find('<') {
        shown.push_str(&rest[..start]);
        rest = &rest[start..];

        let name = rest.trim_start_matches(['<', '/']);
        let name: String = name
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if TAGS.contains(&name.as_str()) {
            rest.find('>').map(|end| end + 1)
        } else {
            None
        };

        // `Vec<u8>` is not a tag, so it stays.
        let end = end.unwrap_or_else(|| {
            shown.push('<');
            1
        });

        rest = &rest[end..];
    }

    shown.push_str(rest);

    let mut lines: Vec<&str> = shown.lines().map(str::trim_end).collect();

    lines.dedup_by(|one, other| one.is_empty() && other.is_empty());

    let text = lines.join("\n").trim().to_string();

    match text.char_indices().nth(BODY) {
        Some((end, _)) => format!("{}\n(the rest was cut)", &text[..end]),
        None => text,
    }
}

fn gh(root: &Path, arguments: &[&str], input: Option<&Value>) -> Result<Value, String> {
    let mut child = Command::new("gh")
        .args(arguments)
        .env("GH_PROMPT_DISABLED", "1")
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "the program `gh` of GitHub is not installed".to_string())?;

    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        stdin
            .write_all(input.to_string().as_bytes())
            .map_err(|error| error.to_string())?;
    }

    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);

        return Err(error.lines().next().unwrap_or("`gh` failed").to_string());
    }

    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}
