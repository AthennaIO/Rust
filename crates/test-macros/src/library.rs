//! The library of the project, `src/lib.rs`, which a test of `tests/` must name to keep it.
//!
//! Rust leaves out of a program a crate that it never names, with its commands, sections,
//! providers and routes, and nothing tells it. `#[athenna::test]` names the library of the
//! package for the project. `athenna-core-macros` does the same for `#[athenna::main]`.

use std::path::Path;

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use toml_edit::DocumentMut;

/// `use my_app as _;` when the code is a test of `tests/`, or a program, of a package that
/// has a library.
pub(crate) fn keep() -> TokenStream {
    // Only a program, or a test of `tests/`, is another crate than the library.
    let outside = std::env::var_os("CARGO_BIN_NAME").is_some()
        || std::env::var_os("CARGO_TARGET_TMPDIR").is_some();

    if !outside {
        return TokenStream::new();
    }

    match name() {
        Some(name) => {
            let name = format_ident!("{name}");

            quote!(#[allow(unused_imports)] use ::#name as _;)
        }
        None => TokenStream::new(),
    }
}

/// The name of the library of the package, from its `Cargo.toml`, or `None` without one.
fn name() -> Option<String> {
    let folder = std::env::var("CARGO_MANIFEST_DIR").ok()?;
    let folder = Path::new(&folder);
    let manifest: DocumentMut = std::fs::read_to_string(folder.join("Cargo.toml"))
        .ok()?
        .parse()
        .ok()?;
    let lib = manifest.get("lib");
    let path = lib
        .and_then(|lib| lib.get("path"))
        .and_then(|path| path.as_str())
        .unwrap_or("src/lib.rs");

    if !folder.join(path).is_file() {
        return None;
    }

    let name = lib
        .and_then(|lib| lib.get("name"))
        .and_then(|name| name.as_str())
        .map(str::to_string)
        .or_else(|| std::env::var("CARGO_PKG_NAME").ok())?;

    Some(name.replace('-', "_"))
}
