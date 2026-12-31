use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Find how the project calls `athenna-artisan`.
///
/// It may be installed alone, through the `athenna` crate or with another name.
pub(crate) fn artisan() -> TokenStream {
    if let Ok(found) = crate_name("athenna-artisan") {
        return path(found, "athenna_artisan");
    }

    match crate_name("athenna-framework") {
        Ok(found) => {
            let athenna = path(found, "athenna");

            quote!(#athenna::artisan)
        }
        Err(_) => quote!(::athenna_artisan),
    }
}

/// linkme writes `#[link_section]`, which Rust reports as unsafe only inside the crate
/// that declares the list. That is `athenna-artisan`, for its own commands.
pub(crate) fn allow_link_section() -> TokenStream {
    if matches!(crate_name("athenna-artisan"), Ok(FoundCrate::Itself)) {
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
