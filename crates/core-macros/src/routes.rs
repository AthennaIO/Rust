use proc_macro2::TokenStream;
use quote::quote;
use syn::{Ident, ItemFn, ReturnType};

use crate::krate;

/// Register a function of routes, for the HTTP server or for the console.
pub(crate) fn expand(attribute: TokenStream, item: ItemFn) -> syn::Result<TokenStream> {
    let list = match attribute.to_string().as_str() {
        "" | "http" => quote!(HTTP_ROUTES),
        "console" => quote!(CONSOLE_ROUTES),
        _ => {
            return Err(syn::Error::new_spanned(
                attribute,
                "write `#[routes]` for the routes of HTTP, or `#[routes(console)]` for the \
                 commands of `Artisan::route()`",
            ));
        }
    };

    let simple = item.sig.asyncness.is_none()
        && item.sig.inputs.is_empty()
        && item.sig.generics.params.is_empty()
        && matches!(item.sig.output, ReturnType::Default);

    if !simple {
        return Err(syn::Error::new_spanned(
            &item.sig,
            "`#[routes]` goes on a function without arguments that returns nothing, as \
             `pub fn http() { Route::get(\"/\", ..); }`",
        ));
    }

    let core = krate::core();
    let allow = krate::allow_link_section();
    let name: &Ident = &item.sig.ident;
    let label = name.to_string();

    Ok(quote! {
        #item

        const _: () = {
            #allow
            #[#core::__private::linkme::distributed_slice(#core::__private::#list)]
            #[linkme(crate = #core::__private::linkme)]
            static ROUTES: #core::__private::Routes = #core::__private::Routes {
                name: ::core::concat!(::core::module_path!(), "::", #label),
                register: #name,
            };
        };
    })
}
