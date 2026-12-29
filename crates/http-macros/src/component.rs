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
        .unwrap_or_else(|| LitStr::new(&camel_case(&ty.to_string()), Span::call_site()));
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

/// The name of a struct in camel case, as `AuthMiddleware` gives `authMiddleware` and
/// `HTTPLogger` gives `httpLogger`.
fn camel_case(name: &str) -> String {
    let chars: Vec<char> = name.chars().filter(|char| *char != '_').collect();
    let upper = chars.iter().take_while(|char| char.is_uppercase()).count();
    // In `HTTPLogger`, the `L` starts the next word.
    let lower = if upper > 1 && upper < chars.len() {
        upper - 1
    } else {
        upper.max(1)
    };

    chars
        .iter()
        .enumerate()
        .map(|(index, char)| {
            if index < lower {
                char.to_lowercase().collect::<String>()
            } else {
                char.to_string()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::camel_case;

    #[test]
    fn the_default_name_is_the_name_of_the_struct_in_camel_case() {
        assert_eq!(camel_case("AuthMiddleware"), "authMiddleware");
        assert_eq!(camel_case("HTTPLogger"), "httpLogger");
        assert_eq!(camel_case("Cors"), "cors");
        assert_eq!(camel_case("ABC"), "abc");
        assert_eq!(camel_case("A"), "a");
    }
}
