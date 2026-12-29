use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{Error, Fields, ItemStruct};

use crate::krate;

/// `#[provider]` on a struct: the boot finds it, with no list to keep.
pub(crate) fn expand(attribute: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    if !attribute.is_empty() {
        return Err(Error::new(
            attribute.span(),
            "`#[provider]` takes nothing: choose the applications with `fn applications()`",
        ));
    }

    let item: ItemStruct = syn::parse2(item)?;

    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            "a provider cannot be generic",
        ));
    }

    let ioc = krate::ioc();
    let allow = krate::allow_link_section();
    let name = &item.ident;
    let label = name.to_string();
    let create = match item.fields {
        Fields::Unit => quote!(#name),
        _ => quote!(<#name as ::core::default::Default>::default()),
    };

    Ok(quote! {
        #item

        const _: () = {
            #allow
            #[#ioc::__private::linkme::distributed_slice(#ioc::__private::PROVIDERS)]
            #[linkme(crate = #ioc::__private::linkme)]
            static REGISTRATION: #ioc::__private::ProviderRegistration =
                #ioc::__private::ProviderRegistration {
                    name: ::core::concat!(::core::module_path!(), "::", #label),
                    create,
                };

            fn create() -> #ioc::__private::BoxedProvider {
                ::std::boxed::Box::new(#create)
            }
        };
    })
}
