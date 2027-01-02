use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Find how the project calls `athenna-database`.
///
/// It may be installed alone, through the `athenna` crate or with another name.
pub(crate) fn database() -> TokenStream {
    if let Ok(found) = crate_name("athenna-database") {
        return path(found, "athenna_database");
    }

    match crate_name("athenna-framework") {
        Ok(found) => {
            let athenna = path(found, "athenna");

            quote!(#athenna::database)
        }
        Err(_) => quote!(::athenna_database),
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
