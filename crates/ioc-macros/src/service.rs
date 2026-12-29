use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    Error, Expr, Fields, Ident, Item, ItemFn, ItemStruct, LitStr, Path, ReturnType, Token, Type,
};

use crate::krate;

/// How long a service lives: `#[service]` or `#[service(transient)]`.
#[derive(Clone, Copy)]
enum Lifetime {
    Singleton,
    Transient,
}

/// What goes between the parentheses of `#[service(..)]`.
struct Arguments {
    lifetime: Lifetime,
    /// The path of `athenna-ioc`, given by the macros of another crate, as
    /// `#[controller]` of `athenna-http`, so a project that has only that crate still
    /// compiles. A project never writes it.
    krate: Option<Path>,
}

impl Parse for Arguments {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut arguments = Self {
            lifetime: Lifetime::Singleton,
            krate: None,
        };

        while !input.is_empty() {
            if input.peek(Token![crate]) {
                input.parse::<Token![crate]>()?;
                input.parse::<Token![=]>()?;
                arguments.krate = Some(input.parse()?);
            } else {
                let name: Ident = input.parse()?;

                arguments.lifetime = match name.to_string().as_str() {
                    "singleton" => Lifetime::Singleton,
                    "transient" => Lifetime::Transient,
                    _ => {
                        return Err(Error::new(
                            name.span(),
                            "use `#[service]` for one value that everybody shares, or `#[service(transient)]` for a new value each time",
                        ));
                    }
                };
            }

            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }

        Ok(arguments)
    }
}

impl Lifetime {
    fn tokens(self, ioc: &TokenStream) -> TokenStream {
        match self {
            Self::Singleton => quote!(#ioc::__private::Lifetime::Singleton),
            Self::Transient => quote!(#ioc::__private::Lifetime::Transient),
        }
    }
}

/// `#[value("key")]` or `#[value("key", default = expr)]` on a field.
struct Value {
    key: LitStr,
    default: Option<Expr>,
}

impl Parse for Value {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let key: LitStr = input.parse()?;

        if key.value().trim().is_empty() {
            return Err(Error::new(key.span(), "the key cannot be empty"));
        }

        if input.is_empty() {
            return Ok(Self { key, default: None });
        }

        input.parse::<Token![,]>()?;

        let name: Ident = input.parse()?;

        if name != "default" {
            return Err(Error::new(
                name.span(),
                "use `#[value(\"key\", default = value)]`",
            ));
        }

        input.parse::<Token![=]>()?;

        Ok(Self {
            key,
            default: Some(input.parse()?),
        })
    }
}

pub(crate) fn expand(attribute: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    match syn::parse2::<Item>(item)? {
        Item::Struct(item) => expand_struct(syn::parse2(attribute)?, item),
        Item::Fn(item) => {
            let arguments: Arguments = syn::parse2(attribute)?;

            expand_function(arguments.lifetime, item)
        }
        Item::Impl(item) => {
            if !attribute.is_empty() {
                return Err(Error::new(
                    attribute.span(),
                    "`#[service]` on an `impl` takes nothing: put `transient` on the struct",
                ));
            }

            crate::mock::expand(item)
        }
        other => Err(Error::new(
            other.span(),
            "`#[service]` goes on a struct, on a function that creates it, or on an `impl`",
        )),
    }
}

fn expand_struct(arguments: Arguments, mut item: ItemStruct) -> syn::Result<TokenStream> {
    let lifetime = arguments.lifetime;

    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            "a service cannot be generic",
        ));
    }

    let ioc = arguments
        .krate
        .map_or_else(krate::ioc, |path| path.to_token_stream());
    let name = item.ident.clone();
    let service = name.to_string();
    let mut values = Vec::new();
    let mut inits = Vec::new();

    for (index, field) in item.fields.iter_mut().enumerate() {
        let label = field
            .ident
            .as_ref()
            .map_or_else(|| index.to_string(), ToString::to_string);
        let ty = field.ty.clone();
        let mut value = None;

        for attribute in &field.attrs {
            if attribute.path().is_ident("value") {
                if value.is_some() {
                    return Err(Error::new(attribute.span(), "a field has one `#[value]`"));
                }

                value = Some(attribute.parse_args::<Value>()?);
            }
        }

        field
            .attrs
            .retain(|attribute| !attribute.path().is_ident("value"));

        let init = match &value {
            None => quote!(#ioc::__private::field::<#ty>()),
            Some(value) => {
                let config = config_path(value.key.span())?;
                let key = &value.key;
                let default = match &value.default {
                    Some(default) => {
                        quote!(#config::DefaultFor::<#ty>::into_default(#default))
                    }
                    None => quote!(#config::__private::fallback::<#ty>()),
                };
                let has_default = value.default.is_some();

                values.push(quote! {
                    if let ::core::option::Option::Some(reason) =
                        #config::__private::value_problem::<#ty>(#key, #has_default)
                    {
                        problems.push(#ioc::__private::problem(#service, #label, reason));
                    }
                });

                quote!(#config::__private::value_or::<#ty>(#key, || #default))
            }
        };

        inits.push((field.ident.clone(), init));
    }

    let build = match &item.fields {
        Fields::Named(_) => {
            let fields = inits.iter().map(|(ident, init)| quote!(#ident: #init));

            quote!(Self { #(#fields),* })
        }
        Fields::Unnamed(_) => {
            let fields = inits.iter().map(|(_, init)| init);

            quote!(Self(#(#fields),*))
        }
        Fields::Unit => quote!(Self),
    };
    let lifetime = lifetime.tokens(&ioc);
    let registration = registration(&ioc, &service, &name.to_token_stream(), &lifetime, &values);

    Ok(quote! {
        #item

        impl #ioc::Service for #name {
            #[doc(hidden)]
            const LIFETIME: #ioc::__private::Lifetime = #lifetime;

            #[doc(hidden)]
            fn build() -> Self {
                #build
            }
        }

        #registration
    })
}

fn expand_function(lifetime: Lifetime, item: ItemFn) -> syn::Result<TokenStream> {
    let signature = &item.sig;

    if let Some(asyncness) = signature.asyncness {
        return Err(Error::new(
            asyncness.span(),
            "a service is created without `.await`: do the async part in the `boot` of a provider",
        ));
    }

    if !signature.inputs.is_empty() {
        return Err(Error::new(
            signature.inputs.span(),
            "a function with `#[service]` takes no arguments: read other services with `Ioc::get()`",
        ));
    }

    if !signature.generics.params.is_empty() {
        return Err(Error::new(
            signature.generics.span(),
            "a service cannot be generic",
        ));
    }

    let ReturnType::Type(_, ty) = &signature.output else {
        return Err(Error::new(
            signature.ident.span(),
            "a function with `#[service]` returns the service it creates",
        ));
    };

    let ioc = krate::ioc();
    let function = &signature.ident;
    let lifetime = lifetime.tokens(&ioc);
    let service = match ty.as_ref() {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .map_or_else(|| function.to_string(), |segment| segment.ident.to_string()),
        _ => function.to_string(),
    };
    let ty = ty.to_token_stream();
    let registration = registration(&ioc, &service, &ty, &lifetime, &[]);

    Ok(quote! {
        #item

        impl #ioc::Service for #ty {
            #[doc(hidden)]
            const LIFETIME: #ioc::__private::Lifetime = #lifetime;

            #[doc(hidden)]
            fn build() -> Self {
                #function()
            }
        }

        #registration
    })
}

/// Register the service, so `Ioc::list()` and `Ioc::has()` find it, and the boot checks its
/// `#[value]` fields.
fn registration(
    ioc: &TokenStream,
    service: &str,
    ty: &TokenStream,
    lifetime: &TokenStream,
    values: &[TokenStream],
) -> TokenStream {
    let allow = krate::allow_link_section();

    quote! {
        const _: () = {
            #allow
            #[#ioc::__private::linkme::distributed_slice(#ioc::__private::SERVICES)]
            #[linkme(crate = #ioc::__private::linkme)]
            static REGISTRATION: #ioc::__private::ServiceEntry = #ioc::__private::ServiceEntry {
                name: #service,
                path: ::core::any::type_name::<#ty>,
                lifetime: #lifetime,
                check,
            };

            #[allow(unused_variables)]
            fn check(problems: &mut #ioc::__private::Found) {
                #(#values)*
            }
        };
    }
}

fn config_path(span: Span) -> syn::Result<TokenStream> {
    krate::config().ok_or_else(|| {
        Error::new(
            span,
            "`#[value]` reads the configuration: add the crate `athenna-config`, or `athenna`",
        )
    })
}
