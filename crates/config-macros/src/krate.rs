use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Find how the project calls `athenna-config`.
///
/// It may be installed alone, through the `athenna` crate or with another name.
pub(crate) fn config() -> TokenStream {
    if let Ok(found) = crate_name("athenna-config") {
        return path(found, "athenna_config");
    }

    match crate_name("athenna-framework") {
        Ok(found) => {
            let athenna = path(found, "athenna");

            quote!(#athenna::config)
        }
        Err(_) => quote!(::athenna_config),
    }
}

/// Tell if the macro is used inside `athenna-config` itself.
pub(crate) fn is_config_itself() -> bool {
    matches!(crate_name("athenna-config"), Ok(FoundCrate::Itself))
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
