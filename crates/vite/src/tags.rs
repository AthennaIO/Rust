//! The tags of the entrypoints, for the Vite server and for the build.

use std::collections::{BTreeMap, HashSet};

use athenna_common::Result;
use athenna_view::{Tag, TagCall};
use serde::Deserialize;
use serde_json::Value;

use crate::config::ViteConfig;
use crate::html::{Attributes, empty, void};
use crate::vite::{self, Kind, Vite};
use crate::{ViteError, hot, manifest};

/// The extensions that Vite compiles to CSS.
const STYLES: [&str; 8] = [
    "css", "less", "sass", "scss", "styl", "stylus", "pcss", "postcss",
];

/// The attributes given in a template, for every tag of the call.
#[derive(Debug, Default)]
pub(crate) struct Given {
    attributes: BTreeMap<String, Value>,
    nonce: Nonce,
}

/// A nonce of the `Content-Security-Policy`: a text for every tag, or one for the scripts
/// and other for the styles, as `ctx.response.csp_nonce()` gives.
#[derive(Debug, Default, Deserialize)]
#[serde(untagged)]
enum Nonce {
    Each {
        script: String,
        style: String,
    },
    All(String),
    #[default]
    None,
}

impl Given {
    pub(crate) fn new(mut attributes: BTreeMap<String, Value>) -> Self {
        let nonce = attributes
            .remove("nonce")
            .and_then(|nonce| serde_json::from_value(nonce).ok())
            .unwrap_or_default();

        Self { attributes, nonce }
    }

    fn nonce(&self, kind: Kind) -> Option<&str> {
        match (&self.nonce, kind) {
            (Nonce::Each { script, .. }, Kind::Script) => Some(script),
            (Nonce::Each { style, .. }, Kind::Style) => Some(style),
            (Nonce::All(nonce), _) => Some(nonce),
            (Nonce::None, _) => None,
        }
    }
}

pub(crate) fn is_style(path: &str) -> bool {
    let path = path.split(['?', '#']).next().unwrap_or(path);

    path.rsplit_once('.')
        .is_some_and(|(_, extension)| STYLES.contains(&extension.to_ascii_lowercase().as_str()))
}

/// The tags of the entrypoints.
pub(crate) fn entrypoints(
    config: &ViteConfig,
    paths: &[String],
    given: &Given,
) -> Result<String, ViteError> {
    if !config.enabled {
        return Ok(String::new());
    }

    match hot::url(config) {
        Some(url) => Ok(of_server(config, &url, paths, given)),
        None => of_build(config, paths, given),
    }
}

fn of_server(config: &ViteConfig, url: &str, paths: &[String], given: &Given) -> String {
    let mut tags = Vec::new();

    // The client of Vite writes the styles inside the page, with this nonce.
    if let Some(nonce) = given.nonce(Kind::Style) {
        let meta = Attributes::default()
            .set("property", "csp-nonce")
            .set("nonce", nonce);

        tags.push(void("meta", &meta));
    }

    let (styles, scripts): (Vec<_>, Vec<_>) = paths.iter().partition(|path| is_style(path));

    for path in styles {
        tags.push(style(config, path, &format!("{url}/{path}"), None, given));
    }

    let client = Attributes::default()
        .set("type", "module")
        .set("nonce", given.nonce(Kind::Script))
        .set("src", format!("{url}/@vite/client"));

    tags.push(empty("script", &client));

    for path in scripts {
        tags.push(script(config, path, &format!("{url}/{path}"), None, given));
    }

    tags.join("\n")
}

/// The tags in the order of the guide of Vite: the styles, the scripts and then the chunks
/// that the browser may load before the scripts ask for them.
fn of_build(config: &ViteConfig, paths: &[String], given: &Given) -> Result<String, ViteError> {
    let manifest = manifest::read(config)?;
    let mut seen = HashSet::new();
    let (mut styles, mut scripts, mut preloads) = (Vec::new(), Vec::new(), Vec::new());

    for path in paths {
        let chunk = manifest::chunk(&manifest, path)?;
        let imports = manifest::imported(&manifest, chunk);

        for chunk in imports.iter().copied().chain([chunk]) {
            for file in &chunk.css {
                if seen.insert(file.clone()) {
                    let integrity = manifest::integrity(&manifest, file);
                    let source = chunk.src.as_deref().unwrap_or(file);

                    styles.push(style(
                        config,
                        source,
                        &vite::url(config, file),
                        integrity,
                        given,
                    ));
                }
            }
        }

        if seen.insert(chunk.file.clone()) {
            let url = vite::url(config, &chunk.file);
            let integrity = chunk.integrity.as_deref();

            match is_style(&chunk.file) {
                true => styles.push(style(config, path, &url, integrity, given)),
                false => scripts.push(script(config, path, &url, integrity, given)),
            }
        }

        for chunk in imports {
            if seen.insert(chunk.file.clone()) {
                let preload = Attributes::default()
                    .set("rel", "modulepreload")
                    .set("nonce", given.nonce(Kind::Script))
                    .set("integrity", chunk.integrity.as_deref())
                    .set("href", vite::url(config, &chunk.file));

                preloads.push(void("link", &preload));
            }
        }
    }

    styles.append(&mut scripts);
    styles.append(&mut preloads);

    Ok(styles.join("\n"))
}

fn style(
    config: &ViteConfig,
    source: &str,
    url: &str,
    integrity: Option<&str>,
    given: &Given,
) -> String {
    // A browser only checks the hash of a file of another site with `crossorigin`.
    let crossorigin = (integrity.is_some() && url.contains("//")).then_some("anonymous");
    let attributes = Attributes::default()
        .set("rel", "stylesheet")
        .set("crossorigin", crossorigin)
        .set("integrity", integrity)
        .all(&vite::attributes(config, Kind::Style, source, url))
        .all(&given.attributes)
        .set("nonce", given.nonce(Kind::Style))
        .set("href", url);

    void("link", &attributes)
}

fn script(
    config: &ViteConfig,
    source: &str,
    url: &str,
    integrity: Option<&str>,
    given: &Given,
) -> String {
    let attributes = Attributes::default()
        .set("type", "module")
        .set("integrity", integrity)
        .all(&vite::attributes(config, Kind::Script, source, url))
        .all(&given.attributes)
        .set("nonce", given.nonce(Kind::Script))
        .set("src", url);

    empty("script", &attributes)
}

/// The script that React Refresh needs before the first component, only of the Vite server.
pub(crate) fn react_refresh(config: &ViteConfig, given: &Given) -> String {
    let Some(url) = config.enabled.then(|| hot::url(config)).flatten() else {
        return String::new();
    };
    let attributes = Attributes::default()
        .set("type", "module")
        .all(&given.attributes)
        .set("nonce", given.nonce(Kind::Script))
        .set("src", format!("{url}/__athenna/react-refresh.js"));

    empty("script", &attributes)
}

/// `@vite(['resources/app/app.tsx'], { nonce })`.
pub(crate) struct ViteTag;

/// One entrypoint, or a list.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entrypoints {
    One(String),
    Many(Vec<String>),
}

impl Tag for ViteTag {
    fn render(&self, tag: &mut TagCall) -> Result<()> {
        let paths = match tag.argument(0)? {
            Entrypoints::One(path) => vec![path],
            Entrypoints::Many(paths) => paths,
        };
        let attributes: Option<BTreeMap<String, Value>> = tag.argument(1)?;

        tag.write_raw(&Vite::tags_with(paths, attributes.unwrap_or_default())?);

        Ok(())
    }
}

/// `@viteReactRefresh({ nonce })`.
pub(crate) struct ReactRefreshTag;

impl Tag for ReactRefreshTag {
    fn render(&self, tag: &mut TagCall) -> Result<()> {
        let attributes: Option<BTreeMap<String, Value>> = tag.argument(0)?;

        tag.write_raw(&Vite::react_refresh_with(attributes.unwrap_or_default()));

        Ok(())
    }
}
