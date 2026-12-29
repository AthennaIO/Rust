use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, Expr, ExprLit, FnArg, GenericParam, Ident, ImplItem, Item, ItemImpl,
    ItemStruct, Lit, Meta, MetaNameValue, Type,
};

use crate::krate;

/// The methods that `Route::resource()` turns into routes, in its order.
const ACTIONS: [(&str, &str); 5] = [
    ("index", "Index"),
    ("store", "Store"),
    ("show", "Show"),
    ("update", "Update"),
    ("delete", "Delete"),
];

pub(crate) fn expand(attribute: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    match syn::parse2::<Item>(item)? {
        Item::Struct(item) => expand_struct(attribute, item),
        Item::Impl(item) => {
            if !attribute.is_empty() {
                return Err(Error::new(
                    attribute.span(),
                    "`#[controller]` on an `impl` takes nothing: put `singleton` on the struct",
                ));
            }

            expand_impl(item)
        }
        other => Err(Error::new(
            other.span(),
            "`#[controller]` goes on the struct of a controller and on its `impl`",
        )),
    }
}

/// The struct is a service of the container, new for each request unless `singleton`.
fn expand_struct(attribute: TokenStream, item: ItemStruct) -> syn::Result<TokenStream> {
    let lifetime = match syn::parse2::<Option<Ident>>(attribute.clone())? {
        None => quote!(transient),
        Some(word) if word == "singleton" => quote!(singleton),
        Some(_) => {
            return Err(Error::new(
                attribute.span(),
                "use `#[controller]` for a new controller in each request, or `#[controller(singleton)]` for one shared by every request",
            ));
        }
    };
    let ioc = krate::ioc();

    Ok(quote! {
        #[#ioc::service(#lifetime, crate = #ioc)]
        #item
    })
}

/// The `impl` tells `Route::resource()` which of its methods exist.
fn expand_impl(item: ItemImpl) -> syn::Result<TokenStream> {
    if item.trait_.is_some() {
        return Err(Error::new(
            item.span(),
            "`#[controller]` goes on the `impl` of the controller itself, not on the `impl` of a trait",
        ));
    }

    let http = krate::http();
    let ty = &item.self_ty;
    let name = quote!(#ty).to_string().replace(' ', "");
    let actions = ACTIONS.iter().filter_map(|(method, kind)| {
        let found = item.items.iter().any(|each| match each {
            ImplItem::Fn(function) => function.sig.ident == method,
            _ => false,
        });

        found.then(|| {
            let method = Ident::new(method, ty.span());
            let kind = Ident::new(kind, ty.span());
            let label = format!("{name}::{method}");

            quote!(#http::__private::Action::new(#http::RouteResourceType::#kind, #label, Self::#method))
        })
    });

    let docs = documented(&item, &http);

    Ok(quote! {
        #item

        impl #http::__private::ResourceController for #ty {
            fn actions() -> ::std::vec::Vec<#http::__private::Action> {
                ::std::vec![#(#actions),*]
            }
        }

        #(#docs)*
    })
}

/// The `///` of each method, for the OpenAPI document of its routes: the first paragraph
/// is the summary, and the rest is the description. A method with generics, or an `impl`
/// with them, cannot be named without its types, so it has none.
fn documented(item: &ItemImpl, http: &TokenStream) -> Vec<TokenStream> {
    if !item.generics.params.is_empty() {
        return Vec::new();
    }

    let ty = &item.self_ty;
    let allow = krate::allow_link_section();

    item.items
        .iter()
        .filter_map(|each| match each {
            ImplItem::Fn(function) => Some(function),
            _ => None,
        })
        .filter(|function| {
            let generic = function
                .sig
                .generics
                .params
                .iter()
                .any(|parameter| !matches!(parameter, GenericParam::Lifetime(_)));
            let hidden = function.sig.inputs.iter().any(|input| match input {
                FnArg::Typed(typed) => matches!(*typed.ty, Type::ImplTrait(_)),
                FnArg::Receiver(_) => false,
            });

            !generic && !hidden
        })
        .filter_map(|function| {
            let (summary, description) = split_docs(&function.attrs)?;
            let method = &function.sig.ident;
            let cfgs = function
                .attrs
                .iter()
                .filter(|attribute| attribute.path().is_ident("cfg"));

            Some(quote! {
                #(#cfgs)*
                const _: () = {
                    #allow
                    #[#http::__private::linkme::distributed_slice(#http::__private::METHOD_DOCS)]
                    #[linkme(crate = #http::__private::linkme)]
                    static DOC: #http::__private::MethodDoc = #http::__private::MethodDoc {
                        id: || #http::__private::type_id_of(&<#ty>::#method),
                        summary: #summary,
                        description: #description,
                    };
                };
            })
        })
        .collect()
}

/// The first paragraph of the `///`, and the rest, or `None` without a `///`.
fn split_docs(attributes: &[Attribute]) -> Option<(String, String)> {
    let lines: Vec<String> = attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("doc"))
        .filter_map(|attribute| match &attribute.meta {
            Meta::NameValue(MetaNameValue {
                value:
                    Expr::Lit(ExprLit {
                        lit: Lit::Str(text),
                        ..
                    }),
                ..
            }) => Some(text.value()),
            _ => None,
        })
        .flat_map(|text| {
            text.split('\n')
                .map(|line| {
                    line.strip_prefix(' ')
                        .unwrap_or(line)
                        .trim_end()
                        .to_string()
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let text = lines.join("\n");
    let text = text.trim();

    if text.is_empty() {
        return None;
    }

    let (summary, description) = text.split_once("\n\n").unwrap_or((text, ""));
    let summary = summary
        .split('\n')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");

    Some((summary, description.trim().to_string()))
}
