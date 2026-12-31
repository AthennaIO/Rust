use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Find how the project calls `athenna-ioc`.
///
/// It may be installed alone, through the `athenna` crate or with another name.
pub(crate) fn ioc() -> TokenStream {
    if let Ok(found) = crate_name("athenna-ioc") {
        return path(found, "athenna_ioc");
    }

    match crate_name("athenna-framework") {
        Ok(found) => {
            let athenna = path(found, "athenna");

            quote!(#athenna::ioc)
        }
        Err(_) => quote!(::athenna_ioc),
    }
}

/// Find how the project calls `athenna-config`, for `#[value]`.
pub(crate) fn config() -> Option<TokenStream> {
    if let Ok(found) = crate_name("athenna-config") {
        return Some(path(found, "athenna_config"));
    }

    let athenna = path(crate_name("athenna-framework").ok()?, "athenna");

    Some(quote!(#athenna::config))
}

/// Tell if the macro is used inside `athenna-ioc` itself.
pub(crate) fn is_ioc_itself() -> bool {
    matches!(crate_name("athenna-ioc"), Ok(FoundCrate::Itself))
}

/// linkme writes `#[link_section]`, which Rust reports as unsafe only inside the crate
/// that declares the list. That is `athenna-ioc`, and only its tests use the macros.
pub(crate) fn allow_link_section() -> TokenStream {
    if is_ioc_itself() {
        quote!(#[allow(unsafe_code)])
    } else {
        TokenStream::new()
    }
}

fn path(found: FoundCrate, own_name: &str) -> TokenStream {
    let name = match found {
        FoundCrate::Itself => format_ident!("{own_name}"),
        // The crate is published as `athenna-framework`, and the code calls it `athenna`.
        FoundCrate::Name(name) if name == "athenna_framework" => format_ident!("athenna"),
        FoundCrate::Name(name) => format_ident!("{name}"),
    };

    quote!(::#name)
}
