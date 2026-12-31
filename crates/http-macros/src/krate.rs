use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Find how the project calls `athenna-http`.
///
/// It may be installed alone, through the `athenna` crate or with another name.
pub(crate) fn http() -> TokenStream {
    if let Ok(found) = crate_name("athenna-http") {
        return path(found, "athenna_http");
    }

    match crate_name("athenna-framework") {
        Ok(found) => {
            let athenna = path(found, "athenna");

            quote!(#athenna::http)
        }
        Err(_) => quote!(::athenna_http),
    }
}

/// The path of `athenna-ioc`, for `#[service]`: always through `athenna-http`, which
/// depends on it, so it is there whatever the features of `athenna` are.
pub(crate) fn ioc() -> TokenStream {
    let http = http();

    quote!(#http::__private::ioc)
}

/// Inside `athenna-http`, which forbids `unsafe`, allow the section of the linker that
/// `linkme` writes. Elsewhere, the lints of the project decide.
pub(crate) fn allow_link_section() -> TokenStream {
    if matches!(crate_name("athenna-http"), Ok(FoundCrate::Itself)) {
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
