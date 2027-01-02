//! `--prepare`: writes the texts of the reviewers in files, for the helpers of the tool that
//! the person is using. It calls no AI, and the texts are the ones of the command.

use std::fs;
use std::path::Path;

use athenna_common::prelude::*;

use super::focus::{self, Context};
use super::report::Review;
use super::{Ask, PULL};

/// Git ignores `target` in a project of Rust, and the sandbox of an agent may write in it.
const FOLDER: &str = "target/athenna/review";
const FINDINGS: &str = include_str!("../../review/answer_findings.md");
const CHECK: &str = include_str!("../../review/answer_check.md");
const COMMENTS: &str = include_str!("../../review/answer_comments.md");
const ROUTE: &str = include_str!("../../review/answer_route.md");

/// Write one file for each reviewer, and say how to use them.
pub(super) fn change(asks: &[Ask], context: &Context, review: &Review) -> Result<String> {
    let steps = write(asks, context)?;

    Ok(format!("{}\n{}\n{steps}", review.about(), review.look()))
}

/// The same for a route, which the first helper has to find.
pub(super) fn route(name: &str, asks: &[Ask], context: &Context) -> Result<String> {
    let steps = write(asks, context)?;
    let file = save(
        context.root,
        "route",
        &format!("{}{ROUTE}", focus::route_prompt(name)),
    )?;

    Ok(format!(
        "{name}\n\nStart one helper `athenna-reviewer` to find the steps of the route, and wait for it:\n  \
         route  {file}\n\nGive these steps to each of the next ones, in the message. {steps}"
    ))
}

fn write(asks: &[Ask], context: &Context) -> Result<String> {
    clean(context.root)?;

    let mut text = String::from(
        "Start one helper `athenna-reviewer` for each of these files, all at the same time:\n",
    );

    for ask in asks {
        let answer = if ask.name == PULL { COMMENTS } else { FINDINGS };
        let file = save(
            context.root,
            &ask.name.replace(", ", "_"),
            &format!("{}{answer}", ask.prompt),
        )?;

        text.push_str(&format!("  {}  {file}\n", ask.name));
    }

    let check = format!("{}{CHECK}", focus::check_prompt(context));
    let file = save(context.root, "check", &check)?;

    text.push_str(&format!(
        "\nThen number all the findings, and give them to one more, which throws away the wrong ones:\n  check  {file}\n\
         \nShow only what it says that is real."
    ));
    Ok(text)
}

/// Take out the texts of the last review, so nobody reads an old one.
fn clean(root: &Path) -> Result<()> {
    let folder = root.join(FOLDER);

    fs::create_dir_all(&folder)?;

    for entry in fs::read_dir(&folder)? {
        let path = entry?.path();

        if path.extension().is_some_and(|extension| extension == "md") {
            fs::remove_file(path)?;
        }
    }

    fs::write(folder.join(".gitignore"), "*\n")?;
    Ok(())
}

fn save(root: &Path, name: &str, text: &str) -> Result<String> {
    let path = format!("{FOLDER}/{name}.md");

    fs::write(root.join(&path), text)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::super::change::Change;
    use super::super::inspect::Route;
    use super::super::pull::Comment;
    use super::super::tests::{project, write as write_file};
    use super::super::{asks, route_asks};
    use super::*;

    #[test]
    fn writes_one_file_for_each_reviewer_and_forgets_the_old_ones() {
        let folder = project();
        let root = folder.path();

        write_file(root, "src/orders.rs", "fn one() {}\nfn three() {}\n");
        write_file(root, "target/athenna/review/old.md", "old");

        let change = Change::read(root, None).unwrap();
        let context = Context {
            root,
            change: &change,
            pull: None,
            route: None,
        };
        let review = Review::new(&change, &Err("there is none".to_string()));
        let text = super::change(&asks(&context, &[]), &context, &review).unwrap();
        let read = |name: &str| fs::read_to_string(root.join(FOLDER).join(name)).unwrap();

        assert!(text.contains("  security, access  target/athenna/review/security_access.md\n"));
        assert!(text.contains("LOOK  No comments of a pull request were read: there is none"));
        assert!(read("data.md").contains("fn three()") && read("data.md").contains("No findings."));
        assert!(read("check.md").contains("fn three()"));
        assert!(!root.join(FOLDER).join("old.md").exists());
        assert_eq!(Change::read(root, None).unwrap().files, ["src/orders.rs"]);
    }

    #[test]
    fn the_comments_have_their_own_reviewer_and_answer() {
        let folder = project();
        let root = folder.path();

        write_file(root, "src/orders.rs", "fn one() {}\n");

        let change = Change::read(root, None).unwrap();
        let context = Context {
            root,
            change: &change,
            pull: None,
            route: None,
        };
        let comment = Comment {
            author: "ana".to_string(),
            is_bot: false,
            file: "src/orders.rs".to_string(),
            line: 1,
            is_outdated: false,
            text: "Why did it go away?".to_string(),
            url: "https://example.com/1".to_string(),
        };
        let review = Review::new(&change, &Err("there is none".to_string()));
        let text = super::change(&asks(&context, &[comment]), &context, &review).unwrap();
        let file = fs::read_to_string(root.join(FOLDER).join("comments.md")).unwrap();

        assert!(text.contains("  comments  target/athenna/review/comments.md\n"));
        assert!(file.contains("Why did it go away?") && file.contains("id | verdict |"));
        assert!(!file.contains("No findings."));
    }

    #[test]
    fn a_route_is_found_by_the_first_helper() {
        let folder = project();
        let root = folder.path();
        let change = Change::whole(root, std::iter::empty());
        let route = Route {
            name: "GET /orders/:id".to_string(),
            steps: Vec::new(),
        };
        let context = Context {
            root,
            change: &change,
            pull: None,
            route: Some(&route),
        };
        let text = super::route(&route.name, &route_asks(&context), &context).unwrap();
        let read = |name: &str| fs::read_to_string(root.join(FOLDER).join(name)).unwrap();

        assert!(text.find("route.md") < text.find("data.md"));
        assert!(read("route.md").contains("GET /orders/:id"));
        assert!(read("data.md").contains("are in the message that you received"));
    }
}
