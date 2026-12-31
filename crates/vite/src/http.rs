//! What `http` needs to serve a frontend: a `Content-Security-Policy` that allows the Vite
//! server while it runs, and a long cache for the files of the build.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use athenna_common::{Path, Result};
use athenna_config::Config;
use athenna_http::{CacheHeaders, Context, Csp, HttpConfig, Server};

use crate::config::{ViteConfig, full};
use crate::{hot, manifest};

const CSP: &str = "http.helmet.content_security_policy";

/// What the pages of Vite load: modules, styles, images, fonts, media, workers and the
/// connection that reloads them.
const DIRECTIVES: [&str; 8] = [
    "script-src",
    "script-src-elem",
    "style-src",
    "style-src-elem",
    "img-src",
    "font-src",
    "media-src",
    "connect-src",
];

pub(crate) fn boot() -> Result<()> {
    cache_build()?;
    Server::middleware(async |_: Context| allow_server());

    Ok(())
}

/// The policy that the application chose, and the server that it allows now.
struct Allowed {
    url: String,
    before: Csp,
}

static ALLOWED: Mutex<Option<Allowed>> = Mutex::new(None);

/// Change the policy of the configuration when the Vite server starts or stops. A route with
/// a policy of its own keeps it.
fn allow_server() -> Result<()> {
    let url = hot::url(&Config::get::<ViteConfig>());
    let mut allowed = ALLOWED.lock().unwrap_or_else(PoisonError::into_inner);

    if allowed.as_ref().map(|allowed| &allowed.url) == url.as_ref() {
        return Ok(());
    }

    if let Some(Allowed { before, .. }) = allowed.take() {
        Config::set(CSP, before)?;
    }

    let before = Config::get::<HttpConfig>()
        .helmet
        .content_security_policy
        .clone();

    if let (Some(url), Some(before)) = (url, before) {
        Config::set(CSP, with_server(&before, &url))?;
        *allowed = Some(Allowed { url, before });
    }

    Ok(())
}

/// The policy with the Vite server in what its pages load.
fn with_server(csp: &Csp, url: &str) -> Csp {
    let text = csp.value().unwrap_or_default();
    let mut directives: Vec<(String, Vec<String>)> = text
        .split(';')
        .filter_map(|directive| {
            let mut parts = directive.split_whitespace().map(ToString::to_string);

            Some((parts.next()?, parts.collect()))
        })
        // It would turn `http://localhost` into `https://localhost` in some browsers.
        .filter(|(name, _)| name != "upgrade-insecure-requests")
        .collect();
    let values = |directives: &[(String, Vec<String>)], name: &str| {
        directives
            .iter()
            .find(|(each, _)| each == name)
            .map(|(_, values)| values.clone())
    };

    for name in DIRECTIVES {
        // Without the directive the browser uses `default-src`, and without both it allows
        // everything. The ones that end in `-elem` use their own directive before it.
        let found = match name.ends_with("-elem") {
            true => values(&directives, name),
            false => values(&directives, name).or_else(|| values(&directives, "default-src")),
        };
        let Some(mut sources) = found else {
            continue;
        };

        sources.retain(|source| source != "'none'");
        sources.push(url.to_string());

        if name == "connect-src" {
            // `http` becomes `ws`, and `https` becomes `wss`.
            sources.push(url.replacen("http", "ws", 1));
        }

        // The client of Vite writes the styles inside the page.
        if name.starts_with("style-src") && !sources.iter().any(|each| each == "'unsafe-inline'") {
            sources.push("'unsafe-inline'".to_string());
        }

        directives.retain(|(each, _)| each != name);
        directives.push((name.to_string(), sources));
    }

    let start = Csp {
        report_only: csp.report_only,
        ..Csp::empty()
    };

    directives
        .into_iter()
        .fold(start, |csp, (name, values)| csp.directive(&name, values))
}

/// Let the browsers keep the files of the build for a year: a new build has new names. Only
/// the files with a hash in the name, and after what the application chose.
fn cache_build() -> Result<()> {
    let config = Config::get::<ViteConfig>();
    let http = Config::get::<HttpConfig>();
    let root = http
        .static_files
        .root
        .clone()
        .unwrap_or_else(|| Path::public(""));
    let build = full(&config.build_directory);

    let (Ok(folder), Ok(manifest)) = (build.strip_prefix(root), manifest::read(&config)) else {
        return Ok(());
    };
    let folder = folder.to_string_lossy().replace('\\', "/");
    let mut files: Vec<&String> = manifest
        .values()
        .flat_map(|chunk| {
            [&chunk.file]
                .into_iter()
                .chain(&chunk.css)
                .chain(&chunk.assets)
        })
        .filter(|file| has_hash(file))
        .collect();

    files.sort();
    files.dedup();

    let year = CacheHeaders::new()
        .public()
        .max_age(Duration::from_secs(365 * 24 * 60 * 60))
        .immutable();
    let mut cache = http.static_files.cache.clone();

    cache.extend(
        files
            .into_iter()
            .map(|file| (format!("/{folder}/{file}").replace("//", "/"), year.clone())),
    );
    Config::set("http.static_files.cache", cache)?;

    Ok(())
}

/// `app-B1cD2eF3.js`, as Vite names a file: 8 letters after `-` or `.`. One of them must be
/// a number or a capital, so `app-document.js` has no hash.
fn has_hash(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    let Some((name, _)) = name.rsplit_once('.') else {
        return false;
    };
    let Some(start) = name.len().checked_sub(8) else {
        return false;
    };

    match (name.get(..start), name.get(start..)) {
        (Some(before), Some(hash)) => {
            before.ends_with(['-', '.'])
                && hash
                    .chars()
                    .all(|each| each.is_ascii_alphanumeric() || "-_".contains(each))
                && hash
                    .chars()
                    .any(|each| each.is_ascii_digit() || each.is_ascii_uppercase())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{Csp, has_hash, with_server};

    const URL: &str = "http://localhost:5173";

    #[test]
    fn the_default_policy_allows_the_vite_server_where_its_pages_need() {
        let csp = with_server(&Csp::new(), URL).to_string();

        for each in [
            "default-src 'self';",
            "script-src 'self' http://localhost:5173;",
            "style-src 'self' https: 'unsafe-inline' http://localhost:5173",
            "img-src 'self' data: http://localhost:5173;",
            "connect-src 'self' http://localhost:5173 ws://localhost:5173;",
        ] {
            assert!(csp.contains(each), "{each} is not in {csp}");
        }

        assert!(!csp.contains("upgrade-insecure-requests"));
        assert!(!csp.contains("script-src-elem"));
    }

    #[test]
    fn a_policy_that_blocks_everything_allows_only_the_server() {
        let csp = Csp::empty().default_src(["'none'"]).report_only();
        let csp = with_server(&csp, "https://vite.test");

        assert!(csp.report_only);
        assert!(csp.to_string().contains("script-src https://vite.test;"));
        assert!(csp.to_string().contains("wss://vite.test"));
    }

    #[test]
    fn a_policy_that_blocks_no_script_stays_without_the_directive() {
        let csp = Csp::empty().frame_ancestors(["'self'"]);

        assert_eq!(with_server(&csp, URL).to_string(), "frame-ancestors 'self'");
    }

    #[test]
    fn only_a_name_of_vite_has_a_hash() {
        assert!(has_hash("app-B1cD2eF3.js"));
        assert!(has_hash("fonts/inter-DiRWgcuc.woff2"));
        assert!(has_hash("root-CvuZa65-.js"));
        assert!(!has_hash("app.js"));
        assert!(!has_hash("app-document.js"));
        assert!(!has_hash("robots"));
        assert!(!has_hash("çaçãoé-é.js"));
    }
}
