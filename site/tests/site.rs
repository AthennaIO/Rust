//! The routes of the website, with a small build instead of the one of `docs:build`, which
//! needs Node.js.
#![allow(clippy::unwrap_used)]

use athenna::prelude::*;
use site::Guide;

/// A build with one page, in a folder of its own.
async fn build() -> Result<()> {
    let folder = Path::vm_tmp(format!("athenna-site-{}", Str::random(12)));
    let guide = Guide::load()?;

    for (name, content) in [
        ("index.html", "<h1>Home</h1>".to_string()),
        ("404.html", "<h1>There is no page here</h1>".into()),
        ("docs/routing.html", "<h1>Routing</h1>".into()),
        (
            "docs/routing.md",
            guide.find("routing").unwrap().markdown.clone(),
        ),
        ("llms.txt", guide.llms()),
        ("search.json", json!(guide.entries()).to_string()),
    ] {
        File::with_content(folder.join(name), content)
            .load()
            .await?;
    }

    Config::set("site.folder", folder.display().to_string())?;

    Ok(())
}

#[athenna::test(http)]
async fn a_person_reads_html() -> Result<()> {
    build().await?;

    let request = TestRequest::new();

    assert_eq!(request.get("/").await.text(), "<h1>Home</h1>");

    let page = request.get("/docs/routing").await;

    assert_eq!(page.text(), "<h1>Routing</h1>");
    page.assert_header_contains(json!({ "vary": "Accept" }));

    Ok(())
}

#[athenna::test(http)]
async fn an_agent_reads_markdown_in_two_ways() -> Result<()> {
    build().await?;

    let request = TestRequest::new();
    let file = request.get("/docs/routing.md").await;
    let asked = request
        .get("/docs/routing")
        .header("accept", "text/markdown, */*")
        .await;

    file.assert_header_contains(json!({ "content-type": "text/markdown; charset=utf-8" }));
    assert!(file.text().starts_with("# Routing\n"));
    assert!(!file.text().contains("# use athenna::prelude"));
    assert_eq!(file.text(), asked.text());

    Ok(())
}

#[athenna::test(http)]
async fn an_address_that_does_not_exist_answers_404() -> Result<()> {
    build().await?;

    let request = TestRequest::new();

    for url in [
        "/nothing",
        "/docs/nothing",
        "/docs/nothing.md",
        "/docs/..%2Findex",
    ] {
        let person = request.get(url).header("accept", "text/html").await;

        person.assert_status_code(404);
        assert_eq!(person.text(), "<h1>There is no page here</h1>", "{url}");

        request
            .get(url)
            .await
            .assert_status_code(404)
            .assert_body_contains(json!({ "help": "Every page of the guide is in /llms.txt." }));
    }

    Ok(())
}

#[athenna::test(http)]
async fn the_search_says_where_to_read() -> Result<()> {
    build().await?;

    let request = TestRequest::new();

    request
        .get("/search")
        .query("q", "route groups")
        .await
        .assert_status_code(200)
        .assert_body_contains(json!({ "query": "route groups" }));

    let found = request
        .get("/search")
        .query("q", "route groups")
        .await
        .json();

    assert_eq!(found["results"][0]["url"], "/docs/routing#route-groups");
    assert_eq!(
        found["results"][0]["markdown"],
        "/docs/routing.md#route-groups"
    );

    let nothing = request.get("/search").query("q", "zzzz").await.json();

    assert_eq!(nothing["results"], json!([]));

    Ok(())
}

#[athenna::test]
fn the_guide_is_the_menu() {
    let guide = Guide::load().unwrap();
    let llms = guide.llms();

    assert!(guide.pages.iter().all(|page| !page.description.is_empty()));
    assert!(
        guide
            .pages
            .iter()
            .all(|page| llms.contains(&format!("/docs/{}.md)", page.slug)))
    );
    // The group and the page have the same name, so the address says which one it is.
    assert!(guide.find("testing-getting-started").is_some());
}
