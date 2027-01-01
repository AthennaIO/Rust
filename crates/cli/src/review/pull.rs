//! The open pull request of the branch and its comments, read with `gh`. It only reads.

use std::path::Path;
use std::process::Command;

use athenna_common::prelude::*;
use serde_json::Value;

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
    pub(super) comments: Vec<Comment>,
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

    let view = gh(root, &arguments)?;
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
        comments: Vec::new(),
    };

    pull.comments = comments(root, &pull)?;
    Ok(pull)
}

fn comments(root: &Path, pull: &Pull) -> Result<Vec<Comment>, String> {
    // https://github.com/owner/repo/pull/7
    let parts: Vec<&str> = pull.url.split('/').collect();
    let [_, _, host, owner, repo, ..] = parts[..] else {
        return Err(format!("the address `{}` is not of GitHub", pull.url));
    };
    let variables = [
        format!("owner={owner}"),
        format!("repo={repo}"),
        format!("query={QUERY}"),
    ];
    let number = format!("number={}", pull.number);
    let mut found = Vec::new();
    let mut after: Option<String> = None;

    loop {
        let mut arguments = vec!["api", "graphql", "--hostname", host, "-F", &number];

        for variable in &variables {
            arguments.extend(["-f", variable]);
        }

        if let Some(after) = &after {
            arguments.extend(["-f", after]);
        }

        let answer = gh(root, &arguments)?;
        let data = &answer["data"]["repository"]["pullRequest"];

        // The comments without a line come whole in each page of the ones with a line.
        found.extend(from_threads(data));

        let page = &data["reviewThreads"]["pageInfo"];

        match page["endCursor"].as_str() {
            Some(cursor) if page["hasNextPage"] == true => after = Some(format!("after={cursor}")),
            _ => {
                found.extend(from_page(data));

                return Ok(found);
            }
        }
    }
}

/// The comments on a line that nobody marked as resolved.
pub(super) fn from_threads(data: &Value) -> Vec<Comment> {
    let threads = list(&data["reviewThreads"]);

    threads
        .filter(|thread| thread["isResolved"] != true)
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

/// The comments about the whole pull request, and the text of each review.
pub(super) fn from_page(data: &Value) -> Vec<Comment> {
    let author = &data["author"]["login"];

    list(&data["reviews"])
        .chain(list(&data["comments"]))
        .filter(|comment| comment["isMinimized"] != true && comment["author"]["login"] != *author)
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

fn gh(root: &Path, arguments: &[&str]) -> Result<Value, String> {
    let output = Command::new("gh")
        .args(arguments)
        .env("GH_PROMPT_DISABLED", "1")
        .current_dir(root)
        .output()
        .map_err(|_| "the program `gh` of GitHub is not installed".to_string())?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);

        return Err(error.lines().next().unwrap_or("`gh` failed").to_string());
    }

    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}
