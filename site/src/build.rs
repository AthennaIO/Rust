use std::collections::BTreeSet;

use athenna::prelude::*;

use crate::guide::{Guide, SITE};
use crate::pages::Pages;

pub(crate) const ROBOTS: &str =
    "User-agent: *\nAllow: /\n\nSitemap: https://rust.athenna.io/sitemap.xml\n";

/// Write every page of the website in `build/site`. Run `npm run build` before it.
#[command("docs:build", load_app)]
pub struct DocsBuild {}

impl Command for DocsBuild {
    async fn handle(&mut self) -> Result<()> {
        if Pages::is_live() {
            return Err(
                Exception::new("Vite is running, so the pages would load from it")
                    .help("Stop `npx vite`, and delete `public/hot` if it is still there."),
            );
        }

        let guide = Guide::load()?;
        let folder = Pages::folder();
        let mut files = vec![
            ("index.html".to_string(), Pages::home(&guide).await?),
            ("404.html".into(), Pages::missing().await?),
            ("llms.txt".into(), guide.llms()),
            ("llms-full.txt".into(), guide.llms_full()),
            ("sitemap.xml".into(), guide.sitemap()),
            ("robots.txt".into(), ROBOTS.into()),
            ("search.json".into(), json!(guide.entries()).to_string()),
        ];

        for page in &guide.pages {
            if let Some(html) = Pages::docs(&guide, &page.slug).await? {
                files.push((format!("docs/{}.html", page.slug), html));
            }

            files.push((format!("docs/{}.md", page.slug), page.markdown.clone()));
        }

        let mut broken = broken_links(&files);

        broken.extend(missing_assets(&files));

        if !broken.is_empty() {
            return Err(Exception::new(format!(
                "{} links go nowhere:\n{}",
                broken.len(),
                broken.join("\n")
            )));
        }

        // Only now, so a build that fails leaves the last one in place.
        Folder::safe_remove(&folder).await?;

        for (name, content) in &files {
            File::with_content(folder.join(name), content.clone())
                .load()
                .await?;
        }

        self.logger.success(format!(
            "{} pages and {} Rust examples in {}",
            guide.pages.len(),
            guide.examples,
            folder.display()
        ));

        Ok(())
    }
}

/// Each link of the HTML to an address or an anchor of the website that does not exist.
fn broken_links(files: &[(String, String)]) -> Vec<String> {
    let mut targets = BTreeSet::new();

    for (name, content) in files {
        let path = format!(
            "/{}",
            name.trim_end_matches(".html").trim_end_matches("index")
        );

        for id in attributes(content, " id=\"") {
            targets.insert(format!("{path}#{id}"));
        }

        targets.insert(path);
    }

    let mut broken = Vec::new();

    for (name, content) in files.iter().filter(|(name, _)| name.ends_with(".html")) {
        let path = format!(
            "/{}",
            name.trim_end_matches(".html").trim_end_matches("index")
        );

        for href in attributes(content, " href=\"") {
            let target = match href {
                _ if href.starts_with('#') => format!("{path}{href}"),
                _ if href.starts_with(SITE) => href[SITE.len()..].to_string(),
                _ if href.starts_with('/') => href.to_string(),
                _ => continue,
            };

            if !target.starts_with("/public/") && !targets.contains(&target) {
                broken.push(format!("{name}: {href}"));
            }
        }
    }

    broken
}

/// The pages without their style, and the files of `public/` that they ask for and that are
/// not there.
fn missing_assets(files: &[(String, String)]) -> BTreeSet<String> {
    let mut missing = BTreeSet::new();

    for (name, html) in files.iter().filter(|(name, _)| name.ends_with(".html")) {
        if !html.contains("rel=\"stylesheet\"") {
            missing.insert(format!("{name}: it has no CSS"));
        }

        for path in attributes(html, " href=\"").chain(attributes(html, " src=\"")) {
            if path.starts_with("/public/") && !File::exists_sync(Path::pwd(&path[1..])) {
                missing.insert(path.to_string());
            }
        }
    }

    missing
}

fn attributes<'a>(html: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    html.split(name)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}

#[cfg(test)]
mod tests {
    use super::broken_links;

    #[test]
    fn finds_the_links_that_go_nowhere() {
        let files = [
            (
                "index.html".to_string(),
                "<a href=\"/docs/a#one\"></a><a href=\"/docs/b\"></a><a href=\"https://x.io\"></a>"
                    .to_string(),
            ),
            (
                "docs/a.html".into(),
                "<h2 id=\"one\"></h2><a href=\"#two\"></a><a href=\"/\"></a>".into(),
            ),
        ];

        assert_eq!(
            broken_links(&files),
            ["index.html: /docs/b", "docs/a.html: #two"]
        );
    }
}
