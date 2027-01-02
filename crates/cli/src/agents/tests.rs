use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::files::{Change, Files, claude_ignores_rules, with_block};
use super::helpers::{self, Settings};
use super::skills::{RULES, SKILLS, rules};
use crate::guide;

const OLD: &[(&str, &str)] = &[
    ("athenna-a/SKILL.md", "one"),
    ("athenna-a/races.md", "two"),
    ("athenna-b/SKILL.md", "three"),
];

fn run(folder: &TempDir, skills: &[(&str, &str)], force: bool) -> Vec<(String, Change)> {
    let mut files = Files::open(folder.path(), force).unwrap();

    files.write_rules(RULES).unwrap();
    files.write_skills(skills).unwrap();
    files.close().unwrap()
}

fn text(folder: &TempDir, path: &str) -> String {
    fs::read_to_string(folder.path().join(path)).unwrap()
}

#[test]
fn writes_the_rules_the_skills_and_the_links() {
    let folder = TempDir::new().unwrap();

    assert_eq!(run(&folder, OLD, false).len(), 6);
    assert!(text(&folder, "AGENTS.md").contains("athenna check"));
    assert_eq!(text(&folder, ".agents/skills/athenna-a/races.md"), "two");
    assert_eq!(text(&folder, ".claude/skills/athenna-a/SKILL.md"), "one");
    assert_eq!(run(&folder, OLD, false), []);
}

#[test]
fn an_update_replaces_what_nobody_changed() {
    let folder = TempDir::new().unwrap();
    let new = [("athenna-a/SKILL.md", "new"), ("athenna-a/races.md", "new")];
    let mine = ".agents/skills/athenna-a/races.md";

    run(&folder, OLD, false);
    fs::write(folder.path().join(mine), "mine").unwrap();

    let changes = run(&folder, &new, false);

    assert!(changes.contains(&(mine.to_string(), Change::Kept)));
    assert!(changes.contains(&(
        ".agents/skills/athenna-b/SKILL.md".to_string(),
        Change::Deleted
    )));
    assert_eq!(text(&folder, mine), "mine");
    assert_eq!(text(&folder, ".agents/skills/athenna-a/SKILL.md"), "new");
    assert_eq!(
        run(&folder, &new, false),
        [(mine.to_string(), Change::Kept)]
    );

    run(&folder, &new, true);
    assert_eq!(text(&folder, mine), "new");
}

#[test]
fn the_rest_of_the_rules_stays_as_it_is() {
    let first = with_block("# Shop\n\nOurs.\n", "one").unwrap();
    let second = with_block(&format!("{first}\nAfter.  \n"), "two").unwrap();

    assert!(second.starts_with("# Shop\n\nOurs.\n\n<!-- athenna:start"));
    assert!(second.contains("\ntwo\n") && !second.contains("\none\n"));
    assert!(second.ends_with("<!-- athenna:end -->\n\nAfter.  \n"));
    assert!(with_block("<!-- athenna:end -->", "one").is_err());
}

#[test]
fn a_record_changed_by_hand_deletes_nothing_else() {
    let folder = TempDir::new().unwrap();
    let hash = "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae";

    fs::write(folder.path().join("foo.txt"), "foo").unwrap();
    fs::create_dir(folder.path().join(".agents")).unwrap();
    fs::write(
        folder.path().join(".agents/athenna.json"),
        format!(r#"{{"foo.txt":"{hash}",".agents/skills/athenna-a/../../../foo.txt":"{hash}"}}"#),
    )
    .unwrap();
    run(&folder, OLD, true);

    assert_eq!(text(&folder, "foo.txt"), "foo");
}

#[cfg(unix)]
#[test]
fn a_link_that_leaves_the_project_is_refused() {
    let folder = TempDir::new().unwrap();
    let other = TempDir::new().unwrap();

    std::os::unix::fs::symlink(other.path(), folder.path().join(".agents")).unwrap();

    let mut files = Files::open(folder.path(), true).unwrap();

    assert!(files.write_skills(OLD).is_err());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn says_when_claude_does_not_read_the_rules() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("CLAUDE.md");

    assert!(!claude_ignores_rules(folder.path()));
    fs::write(&path, "# Shop\n").unwrap();
    assert!(claude_ignores_rules(folder.path()));
    fs::write(&path, "@AGENTS.md\n").unwrap();
    assert!(!claude_ignores_rules(folder.path()));
}

#[test]
fn every_file_of_the_skills_is_in_the_program() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills");
    let mut files = BTreeSet::new();

    for skill in fs::read_dir(&root).unwrap() {
        let skill = skill.unwrap().path();

        if skill.is_dir() {
            for file in fs::read_dir(&skill).unwrap() {
                let path = file.unwrap().path();

                files.insert(path.strip_prefix(&root).unwrap().display().to_string());
            }
        }
    }

    let listed: BTreeSet<_> = SKILLS.iter().map(|(path, _)| path.to_string()).collect();

    assert_eq!(files, listed);
}

#[test]
fn a_skill_has_a_name_and_says_when_to_use_it() {
    for (path, text) in SKILLS {
        let Some(name) = path.strip_suffix("/SKILL.md") else {
            continue;
        };
        let header = text.strip_prefix("---\n").unwrap();
        let (header, _) = header.split_once("\n---\n").unwrap();

        assert!(header.contains(&format!("name: {name}\n")), "{path}");
        assert!(header.contains("\ndescription: Use "), "{path}");
        assert!(RULES.contains(name), "the rules do not name {name}");
    }
}

fn settings(text: &str) -> athenna_common::Result<Settings> {
    Settings::read(serde_json::from_str(text).unwrap())
}

#[test]
fn each_tool_has_helpers_that_only_read() {
    let all = settings(r#"{"opencode_model":"google/gemini-2.5-flash"}"#).unwrap();
    let files = helpers::files(&all);
    let text = |path: &str| {
        let (_, text) = files.iter().find(|(name, _)| name == path).unwrap();

        text.as_str()
    };

    assert_eq!(files.len(), 6);
    assert!(files.iter().all(|(path, text)| {
        helpers::is_helper(path) && text.to_lowercase().contains("you only read.")
    }));
    assert!(
        text(".claude/agents/athenna-reader.md")
            .contains("\ntools: Read, Grep, Glob\nmodel: haiku\n---\n")
    );
    assert!(text(".claude/agents/athenna-reviewer.md").contains("\nmodel: inherit\n"));
    assert!(text(".codex/agents/athenna-reader.toml").contains("\nmodel = \"gpt-6-luna\"\n"));
    assert!(!text(".codex/agents/athenna-reviewer.toml").contains("\nmodel"));
    assert!(
        text(".opencode/agents/athenna-reader.md")
            .contains("\nmodel: google/gemini-2.5-flash\npermission:\n  \"*\": deny\n")
    );
    assert!(!helpers::is_helper(".claude/agents/ours.md"));
    assert!(!helpers::is_helper(".claude/agents/athenna-a/../../x.md"));
}

#[test]
fn opencode_has_no_reader_without_a_model() {
    let files = helpers::files(&Settings::default());

    assert_eq!(files.len(), 5);
    assert!(rules(&Settings::default()).contains("athenna-reader"));
    assert!(settings(r#"{"opencode_model":"gemini"}"#).is_err());
    assert!(settings(r#"{"opencode_model":"a/b\npermission: {}"}"#).is_err());
}

#[test]
fn a_project_turns_the_reader_off() {
    let folder = TempDir::new().unwrap();
    let off = settings(r#"{"reader":false}"#).unwrap();
    let path = ".claude/agents/athenna-reader.md";
    let run = |settings: &Settings| {
        let mut files = Files::open(folder.path(), false).unwrap();

        files.write_rules(&rules(settings)).unwrap();
        files.write_helpers(&helpers::files(settings)).unwrap();
        files.write_skills(OLD).unwrap();
        files.close().unwrap()
    };

    run(&Settings::default());
    assert!(text(&folder, "AGENTS.md").contains("athenna-reader"));
    assert!(run(&off).contains(&(path.to_string(), Change::Deleted)));
    assert!(!folder.path().join(path).exists());
    assert!(!text(&folder, "AGENTS.md").contains("athenna-reader"));
}

/// The skills send the agent to the guide, and a section may change its name.
#[test]
fn what_the_skills_tell_to_read_exists() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut pages = Vec::new();

    for folder in fs::read_dir(crates).unwrap() {
        let folder = folder.unwrap();
        let name = folder.file_name().to_string_lossy().to_string();

        pages.extend(guide::read_folder(&name, &folder.path().join("guide")).unwrap());
    }

    let mut links = 0;

    for (path, text) in SKILLS.iter().chain([&("AGENTS.md", RULES)]) {
        for part in text.split("`athenna guide ").skip(1) {
            let target = part.split('`').next().unwrap();

            if target.starts_with('-') {
                continue;
            }

            let (name, section) = target.split_once('#').unwrap_or((target, ""));
            let page = pages.iter().find(|page| page.name == name);
            let found =
                page.is_some_and(|page| section.is_empty() || page.section(section).is_some());

            assert!(found, "{path} sends to `{target}`, which does not exist");
            links += 1;
        }

        for part in text.split("](").skip(1) {
            let file = part.split(')').next().unwrap();

            if file.starts_with("https://") {
                continue;
            }

            let folder = path.split('/').next().unwrap();
            let target = format!("{folder}/{file}");

            assert!(
                SKILLS.iter().any(|(path, _)| *path == target),
                "{path} links to `{file}`, which does not exist"
            );
        }
    }

    assert!(links > 20);
}
