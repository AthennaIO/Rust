use std::fs;
use std::path::Path;

use super::baseline::{Baseline, FILE};
use super::finding::{Finding, Rule};
use super::language::Language;
use super::settings::{Project, Settings};
use super::source::Source;
use super::{check, run, slop};

/// The rules that the file breaks, with their lines.
fn lint_in(path: &str, text: &str, settings: &Settings) -> Vec<(Rule, usize)> {
    let source = Source::parse(path, text).unwrap();
    check(&source, settings)
        .into_iter()
        .map(|finding| (finding.rule, finding.line))
        .collect()
}

fn lint(text: &str) -> Vec<(Rule, usize)> {
    lint_in("src/services/orders.rs", text, &Settings::default())
}

fn lint_in_portuguese(text: &str) -> Vec<(Rule, usize)> {
    lint_in(
        "src/services/pedidos.rs",
        text,
        &Settings {
            language: Language::Pt,
            ..Settings::default()
        },
    )
}

/// A function with this many lines of code.
fn function(lines: usize) -> String {
    format!("fn total() {{\n{}}}\n", "    add(1);\n".repeat(lines))
}

#[test]
fn a_long_function_that_does_one_thing_is_fine() {
    assert_eq!(lint(&function(200)), []);
    assert_eq!(lint(&function(201)), [(Rule::FunctionTooLong, 1)]);
}

#[test]
fn a_long_function_that_decides_a_lot_is_one_to_look_at() {
    let decisions = |count: usize| "if late { add(1); } else { add(2); }\n".repeat(count);
    let text = |lines: usize, count: usize| {
        function(lines).replacen("{\n", &format!("{{\n{}", decisions(count)), 1)
    };

    assert_eq!(lint(&text(45, 11)), [(Rule::BusyFunction, 1)]);
    assert_eq!(lint(&text(45, 10)), []);
    assert_eq!(lint(&text(30, 11)), []);
    assert!(Rule::BusyFunction.is_hint());
}

#[test]
fn blank_lines_and_comments_are_not_lines_of_code() {
    let text = function(200).replacen("add(1);\n", "add(1);\n\n    // The bank rounds up.\n", 20);

    assert_eq!(lint(&text), []);
}

#[test]
fn the_tests_of_a_file_do_not_count_in_its_size() {
    let line = "const A: u8 = 1;\n".repeat(400);

    assert_eq!(
        lint(&format!("{line}#[cfg(test)]\nmod tests {{\n{line}}}\n")),
        []
    );
    assert_eq!(
        lint(&format!("{line}const B: u8 = 1;\n")),
        [(Rule::FileTooLong, 1)]
    );
}

#[test]
fn self_is_not_an_argument() {
    let text = |arguments: &str| format!("impl A {{ fn a({arguments}) {{}} }}");

    assert_eq!(lint(&text("&self, a: u8, b: u8, c: u8, d: u8, e: u8")), []);
    assert_eq!(
        lint(&text("a: u8, b: u8, c: u8, d: u8, e: u8, f: u8")),
        [(Rule::TooManyArguments, 1)]
    );
}

#[test]
fn an_else_if_is_not_a_new_level() {
    let same = "fn a() { if a { b() } else if c { d() } else if e { f() } else if g { h() } }";
    let deep = "fn a() {\n for a in b {\n if c {\n while d {\n if e { f() } } } } }";

    assert_eq!(lint(same), []);
    assert_eq!(lint(deep), [(Rule::NestedTooDeep, 5)]);
}

#[test]
fn a_comment_may_have_three_lines() {
    assert_eq!(
        lint("// The bank sends it twice.\n// One\n// Two\nfn a() {}"),
        []
    );
    assert_eq!(
        lint("fn a() {}\n// The bank\n// sends\n// it\n// twice\n"),
        [(Rule::CommentTooLong, 2)]
    );
}

#[test]
fn what_looks_like_a_comment_inside_a_text_is_not_one() {
    let text = r####"
fn a() {
    get("https://example.com/2027-01-31");
    get(r#"// 2027-01-31 " //"#);
    get('/');
    get(b"/* #123 */");
}
"####;

    assert_eq!(lint(text), []);
}

#[test]
fn reads_a_block_with_another_inside() {
    let source = Source::parse("a.rs", "/* one /* two */ three */ fn a() {} // four").unwrap();
    let texts: Vec<_> = source
        .comments
        .iter()
        .map(|comment| comment.lines.join(""))
        .collect();

    assert_eq!(texts, ["one /* two */ three", "four"]);
    assert!(source.comments[1].after_code);
}

#[test]
fn the_story_of_a_change_goes_in_the_commit() {
    for comment in [
        "Since 2027-01-31 it waits.",
        "It waits (31/01/2027).",
        "It waits, see #123.",
    ] {
        assert_eq!(
            lint(&format!("// {comment}\nfn a() {{}}")),
            [(Rule::CommentWithHistory, 1)],
            "{comment}"
        );
        assert_eq!(
            lint(&format!("/// {comment}\nfn a() {{}}")),
            [(Rule::CommentWithHistory, 1)],
            "{comment}"
        );
    }

    for comment in [
        "As `2027-01-31`.",
        "One of 1/2.",
        "Since 1970-01-01.",
        "The RFC 9110, and UTF-8.",
        "The color #fff.",
    ] {
        assert_eq!(lint(&format!("// {comment}\nfn a() {{}}")), [], "{comment}");
    }
}

#[test]
fn the_example_of_a_description_has_no_limit() {
    let example = "/// let a = 1; // 2027-01-31\n".repeat(20);

    assert_eq!(
        lint(&format!(
            "/// Adds.\n///\n/// ```\n{example}/// ```\nfn a() {{}}"
        )),
        []
    );
}

#[test]
fn finds_dividers_and_old_code() {
    assert_eq!(
        lint("// -------- Orders\nfn a() {}"),
        [(Rule::CommentDivider, 1)]
    );
    assert_eq!(
        lint("fn a() {\n    // let total = add(1);\n    // total.save();\n}"),
        [(Rule::CommentedCode, 2)]
    );
    assert_eq!(
        lint("// It calls `add(1);` first, then the bank (once);\nfn a() {}"),
        []
    );
}

#[test]
fn a_project_has_one_language() {
    for text in [
        // athenna-allow mixed_language: the text that the rule has to find
        "fn sync_agenda_cliente() {}",
        "struct FaturasAttachment;",
        "fn a() { let pedido = 1; }",
        // athenna-allow mixed_language: the text that the rule has to find
        "// Quando o banco manda duas vezes, ignora.\nfn a() {}",
        "fn a() { Log::info(\"O pedido não foi pago\"); }",
        "fn a() { json!({ \"msg\": \"el pago no fue creado\" }); }",
    ] {
        assert!(
            lint(text)
                .iter()
                .any(|(rule, _)| *rule == Rule::MixedLanguage),
            "{text}"
        );
    }

    assert_eq!(
        lint(
            "// When the bank sends it twice, skip it.\nfn sync_meeting() { let e = \"São Paulo\"; }"
        ),
        []
    );
}

#[test]
fn a_project_may_be_in_portuguese() {
    // athenna-allow mixed_language: the text that the rule has to accept
    assert_eq!(
        lint_in_portuguese("// Quando o banco manda duas vezes, ignora.\nfn find_cliente() {}"),
        []
    );
    assert_eq!(
        lint_in_portuguese("fn cancela_invoice() {}"),
        [(Rule::MixedLanguage, 1)]
    );
    assert_eq!(
        lint_in_portuguese("// When the bank sends it twice, skip it.\nfn a() {}"),
        [(Rule::MixedLanguage, 1)]
    );
}

#[test]
fn the_glossary_is_right_in_any_language() {
    let settings = Settings {
        glossary: ["boleto".to_string()].into(),
        ..Settings::default()
    };

    assert_eq!(lint("fn pay_boleto() {}"), [(Rule::MixedLanguage, 1)]);
    assert_eq!(lint_in("src/a.rs", "fn pay_boleto() {}", &settings), []);
}

#[test]
fn each_thing_has_its_place() {
    let settings = Settings::default();
    let env = "fn a() { std::env::var(\"APP_KEY\"); }";
    let query = "fn a() { Database::raw(\"SELECT 1\"); }";

    assert_eq!(
        lint_in("src/services/a.rs", env, &settings),
        [(Rule::EnvOutsideConfig, 1)]
    );
    assert_eq!(lint_in("src/config/app.rs", env, &settings), []);
    assert_eq!(lint_in("tests/a.rs", env, &settings), []);
    assert_eq!(
        lint_in("src/http/controllers/a.rs", query, &settings),
        [(Rule::QueryInController, 1)]
    );
    assert_eq!(lint_in("src/services/a.rs", query, &settings), []);
    assert_eq!(
        lint_in("src/utils.rs", "", &settings),
        [(Rule::CatchAllFile, 1)]
    );
}

#[test]
fn a_controller_is_found_in_any_folder() {
    let settings = Settings::default();
    let query = "fn a() { Database::raw(\"SELECT 1\"); }";
    let text = format!(
        "#[service]\nstruct S;\nimpl S {{ {query} }}\n#[controller]\nstruct C;\nimpl C {{ {query} }}"
    );

    for path in ["src/domains/orders/http/order_controller.rs", "src/lib.rs"] {
        assert_eq!(
            lint_in(path, &text, &settings),
            [(Rule::QueryInController, 6)],
            "{path}"
        );
    }

    let mcp = format!("#[athenna::mcp_controller]\nstruct C;\nimpl C {{ {query} }}");

    assert_eq!(
        lint_in("src/a.rs", &mcp, &settings),
        [(Rule::QueryInController, 3)]
    );
}

#[test]
fn a_test_has_to_check_something() {
    let helper = "fn total_is(a: u8) { assert_eq!(a, 1); }\n#[test]\nfn adds() { total_is(1); }";

    assert_eq!(
        lint("#[tokio::test]\nasync fn adds() { add(1).await; }"),
        [(Rule::TestWithoutAssert, 2)]
    );
    assert_eq!(lint(helper), []);
    assert_eq!(lint("#[test]\n#[should_panic]\nfn adds() { add(1); }"), []);
    assert_eq!(
        lint("#[test]\n#[ignore]\nfn adds() { assert!(true); }"),
        [(Rule::IgnoredTest, 2)]
    );
}

#[test]
fn an_error_is_not_ignored_without_a_reason() {
    for line in [
        "save().ok();",
        "let _ = save();",
        "match save() { Ok(_) => b(), Err(_) => {} }",
    ] {
        assert_eq!(
            lint(&format!("fn a() {{\n{line}\n}}")),
            [(Rule::IgnoredError, 2)],
            "{line}"
        );
        assert_eq!(
            lint(&format!("fn a() {{\n// It is only a hint.\n{line}\n}}")),
            [],
            "{line}"
        );
    }

    assert_eq!(lint("fn a() { let b = save().ok(); let _ = b; }"), []);
}

#[test]
fn finds_the_same_function_with_other_names() {
    let body = |name: &str| {
        format!(
            "for item in {name} {{ if item.paid {{ total += item.price * item.count; }} else {{ late.push(item); }} }}"
        )
    };
    let text = format!(
        "fn a(orders: A) {{ {0} {0} {0} }}\nfn b(sales: A) {{ {1} {1} {1} }}\nfn c(sales: A) {{ {1} }}",
        body("orders"),
        body("sales")
    );
    let found = slop::repeated(&[Source::parse("src/a.rs", &text).unwrap()]);
    let places: Vec<_> = found
        .iter()
        .map(|finding| (finding.rule, finding.line))
        .collect();

    assert_eq!(places, [(Rule::RepeatedFunction, 2)]);
}

#[test]
fn a_field_with_the_name_of_a_variable_makes_another_function() {
    let body = |from: &str, to: &str| {
        let line = format!("flash.{from}.retain(|{from}| {from} != key); flash.{to}.push(key);");

        line.repeat(3)
    };
    let text = format!(
        "fn a() {{ {} }}\nfn b() {{ {} }}",
        body("old", "new"),
        body("new", "old")
    );

    assert_eq!(
        slop::repeated(&[Source::parse("src/a.rs", &text).unwrap()]).len(),
        0
    );
}

#[test]
fn the_fields_of_a_pattern_make_another_function() {
    let body = |field: &str| format!("Error::A {{ {field}, .. }} => *{field},").repeat(8);
    let text = format!(
        "fn line(a: A) -> u8 {{ match a {{ {} }} }}\nfn col(a: A) -> u8 {{ match a {{ {} }} }}",
        body("line"),
        body("col")
    );

    assert_eq!(
        slop::repeated(&[Source::parse("src/a.rs", &text).unwrap()]).len(),
        0
    );
}

#[test]
fn the_docs_of_a_method_are_not_a_comment() {
    let text = |lines: usize| {
        let docs = "/// What it does.\n".repeat(lines);

        format!("{docs}///\n/// ```\n/// add(1);\n/// add(2);\n/// ```\npub fn add() {{}}")
    };

    assert_eq!(lint(&text(5)), []);
    assert_eq!(lint(&text(6)), [(Rule::DocTooLong, 1)]);
}

#[test]
fn an_allow_needs_a_rule_and_a_reason() {
    let text = |allow: &str| format!("// {allow}\n#[inline]\n{}", function(201));

    assert_eq!(
        lint(&text(
            "athenna-allow function_too_long: a table of the bank"
        )),
        []
    );
    assert_eq!(
        lint(&text("athenna-allow function_too_long")),
        [(Rule::FunctionTooLong, 3), (Rule::AllowWithoutReason, 1)]
    );
    assert_eq!(
        lint(&text("athenna-allow long: a table")),
        [(Rule::FunctionTooLong, 3), (Rule::AllowWithoutReason, 1)]
    );
    assert_eq!(
        lint("#[allow(dead_code)]\nfn a() {}"),
        [(Rule::AllowWithoutReason, 1)]
    );
    assert_eq!(
        lint("#[allow(dead_code, reason = \"only in Windows\")]\nfn a() {}"),
        []
    );
}

#[test]
fn an_allow_covers_the_whole_item_and_nothing_else() {
    let allow = "// athenna-allow ignored_error: the cache is only a hint";
    let one = format!("/// Saves.\n{allow}\nfn a() {{\nb();\nsave().ok();\n}}\n");
    let two = format!("{one}fn c() {{\nsave().ok();\n}}");

    assert_eq!(lint(&one), []);
    assert_eq!(lint(&two), [(Rule::IgnoredError, 8)]);
}

/// Write a project with a `Cargo.toml` that ends with this text.
fn project(folder: &Path, settings: &str) -> Project {
    let manifest =
        format!("[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{settings}");

    fs::create_dir_all(folder.join("src")).unwrap();
    fs::write(folder.join("Cargo.toml"), manifest).unwrap();
    fs::write(folder.join("src/lib.rs"), function(6)).unwrap();

    Project::find(folder).unwrap()
}

#[test]
fn reads_the_settings_of_cargo() {
    let folder = tempfile::tempdir().unwrap();
    let project = project(
        folder.path(),
        "[package.metadata.athenna.lint]\nfunction_lines = 5\nlanguage = \"pt\"\n",
    );

    assert_eq!(project.settings.language, Language::Pt);
    assert_eq!(project.settings.file_lines, 400);

    let rules: Vec<_> = run(&project)
        .unwrap()
        .into_iter()
        .map(|finding| (finding.rule, finding.file))
        .collect();

    assert_eq!(rules, [(Rule::FunctionTooLong, "src/lib.rs".to_string())]);
}

#[test]
fn refuses_a_rule_that_does_not_exist() {
    let folder = tempfile::tempdir().unwrap();

    project(folder.path(), "");

    let manifest = fs::read_to_string(folder.path().join("Cargo.toml")).unwrap();

    fs::write(
        folder.path().join("Cargo.toml"),
        format!("{manifest}[package.metadata.athenna.lint]\noff = [\"long\"]\n"),
    )
    .unwrap();

    let error = Project::find(folder.path()).err().unwrap();

    assert!(
        error.message.contains("no rule `long`"),
        "{}",
        error.message
    );
}

fn findings(count: usize) -> Vec<Finding> {
    let finding = Finding {
        rule: Rule::IgnoredError,
        file: "src/a.rs".to_string(),
        line: 1,
        message: String::new(),
    };

    vec![finding; count]
}

#[test]
fn the_baseline_only_goes_down() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let accepted = || Baseline::read(root).unwrap().total();

    Baseline::count(&findings(3)).write(root).unwrap();
    assert_eq!(accepted(), 3);

    Baseline::count(&findings(5)).write(root).unwrap();
    assert_eq!(accepted(), 3);

    Baseline::count(&findings(1)).write(root).unwrap();
    assert_eq!(accepted(), 1);
    assert!(root.join(FILE).exists());
}

#[test]
fn the_baseline_hides_what_it_accepts() {
    let baseline = Baseline::count(&findings(2));

    assert_eq!(baseline.new_ones(findings(2)).len(), 0);
    assert_eq!(baseline.new_ones(findings(3)).len(), 3);
}
