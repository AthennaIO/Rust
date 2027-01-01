use heck::ToSnakeCase;
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Error, Ident, ItemStruct, LitStr, Token};

use crate::krate;

/// What the attribute makes of the struct.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Middleware,
    Interceptor,
    Terminator,
}

impl Kind {
    fn attribute(self) -> &'static str {
        match self {
            Self::Middleware => "middleware",
            Self::Interceptor => "interceptor",
            Self::Terminator => "terminator",
        }
    }

    fn constructor(self) -> Ident {
        format_ident!("{}", self.attribute())
    }
}

/// `name = "auth"`, `global` and `singleton`, in any order.
#[derive(Default)]
struct Settings {
    name: Option<LitStr>,
    global: bool,
    singleton: bool,
}

impl Parse for Settings {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut settings = Self::default();

        while !input.is_empty() {
            let word: Ident = input.parse()?;

            if word == "name" {
                input.parse::<Token![=]>()?;
                settings.name = Some(input.parse()?);
            } else if word == "global" {
                settings.global = true;
            } else if word == "singleton" {
                settings.singleton = true;
            } else {
                return Err(Error::new(
                    word.span(),
                    "use `name = \"...\"`, `global` or `singleton`",
                ));
            }

            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(settings)
    }
}

pub(crate) fn expand(
    kind: Kind,
    attribute: TokenStream,
    item: TokenStream,
) -> syn::Result<TokenStream> {
    let settings: Settings = syn::parse2(attribute)?;
    let item: ItemStruct = syn::parse2(item).map_err(|error| {
        Error::new(
            error.span(),
            format!("`#[{}]` goes on a struct", kind.attribute()),
        )
    })?;

    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            format!(
                "a struct with `#[{}]` has no generic parameters, so a route finds it by its name",
                kind.attribute()
            ),
        ));
    }

    let ioc = krate::ioc();
    let http = krate::http();
    let allow = krate::allow_link_section();
    let ty = &item.ident;
    let lifetime = if settings.singleton {
        quote!(singleton)
    } else {
        quote!(transient)
    };
    let name = settings
        .name
        .unwrap_or_else(|| LitStr::new(&ty.to_string().to_snake_case(), Span::call_site()));
    let global = settings.global;
    let constructor = kind.constructor();

    Ok(quote! {
        #[#ioc::service(#lifetime, crate = #ioc)]
        #item

        const _: () = {
            #allow
            #[#http::__private::linkme::distributed_slice(#http::__private::REGISTRATIONS)]
            #[linkme(crate = #http::__private::linkme)]
            static REGISTRATION: #http::__private::Registration = #http::__private::Registration {
                name: #name,
                global: #global,
                build: #http::__private::Registered::#constructor::<#ty>,
            };
        };
    })
}

#[cfg(test)]
mod tests {
    use super::ToSnakeCase;

    #[test]
    fn the_default_name_is_the_name_of_the_struct_in_snake_case() {
        assert_eq!("AuthMiddleware".to_snake_case(), "auth_middleware");
        assert_eq!("HTTPLogger".to_snake_case(), "http_logger");
        assert_eq!("Cors".to_snake_case(), "cors");
        assert_eq!("ABC".to_snake_case(), "abc");
        assert_eq!("A".to_snake_case(), "a");
    }
}
