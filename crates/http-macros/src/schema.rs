use std::collections::HashSet;

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Data, DeriveInput, Error, Fields, Ident, LitInt, LitStr, Token, Type};

use crate::krate;

/// The parts of a request, in the order Athenna reads them, so the problems of a 422 come
/// in this order too.
const PARTS: [(&str, &str); 4] = [
    ("body", "Body"),
    ("headers", "Headers"),
    ("params", "Params"),
    ("query", "Query"),
];

pub(crate) fn derive(input: &DeriveInput) -> syn::Result<TokenStream> {
    let ident = &input.ident;

    if !input.generics.params.is_empty() {
        return Err(Error::new(
            input.generics.span(),
            "`#[derive(RouteSchema)]` works with a struct without generics",
        ));
    }

    let Data::Struct(data) = &input.data else {
        return Err(Error::new(
            ident.span(),
            "`#[derive(RouteSchema)]` works with a struct whose fields are `params`, `query`, `body` and `headers`",
        ));
    };
    let mut found: Vec<(String, Type)> = Vec::new();
    let unit = match &data.fields {
        Fields::Unit => true,
        Fields::Named(fields) => {
            for field in &fields.named {
                let name = field
                    .ident
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default();

                if !PARTS.iter().any(|(part, _)| *part == name) {
                    return Err(Error::new(
                        field.span(),
                        format!(
                            "a `RouteSchema` has the fields `params`, `query`, `body` and `headers`, not `{name}`"
                        ),
                    ));
                }

                found.push((name, field.ty.clone()));
            }

            false
        }
        Fields::Unnamed(_) => {
            return Err(Error::new(
                data.fields.span(),
                "a `RouteSchema` has named fields: `params`, `query`, `body` and `headers`",
            ));
        }
    };
    let answers = read_answers(&input.attrs)?;
    let http = krate::http();
    let private = quote!(#http::__private);
    let schemars = quote!(#private::schemars);
    let field = |name: &str| {
        found
            .iter()
            .find(|(each, _)| each == name)
            .map(|(_, ty)| ty)
    };

    let types = PARTS.iter().map(|(name, kind)| {
        let kind = Ident::new(kind, ident.span());
        let ty = field(name).map_or_else(|| quote!(#private::Value), |ty| quote!(#ty));

        quote!(type #kind = #ty;)
    });
    let reads = PARTS.iter().filter_map(|(name, kind)| {
        let ty = field(name)?;
        let variable = Ident::new(name, ident.span());
        let kind = Ident::new(kind, ident.span());

        Some(quote! {
            let #variable = __reader.part::<#ty>(#private::Part::#kind).await?;
        })
    });
    let names: Vec<Ident> = PARTS
        .iter()
        .filter(|(name, _)| field(name).is_some())
        .map(|(name, _)| Ident::new(name, ident.span()))
        .collect();
    let built = if unit {
        quote!(Self)
    } else {
        quote!(Self { #(#names),* })
    };
    let accessors = PARTS.iter().map(|(name, kind)| {
        let function = Ident::new(name, ident.span());
        let kind = Ident::new(kind, ident.span());
        let own = Ident::new(name, ident.span());
        let value = match field(name) {
            Some(_) => quote!(&self.#own),
            None => quote!(__request.part(#private::Part::#kind)),
        };

        quote! {
            fn #function<'a>(&'a self, __request: &'a #private::RequestParts) -> &'a Self::#kind {
                #value
            }
        }
    });
    let described = PARTS.iter().map(|(name, _)| {
        let own = Ident::new(name, ident.span());
        let schema = match (field(name), *name) {
            (None, _) => quote!(::std::option::Option::None),
            (Some(ty), "body") => {
                quote!(::std::option::Option::Some(#private::schema_of::<#ty>(__generator)))
            }
            (Some(ty), _) => {
                quote!(::std::option::Option::Some(#private::Parts::object_of::<#ty>(__generator)))
            }
        };

        quote!(#own: #schema)
    });
    let kinds: Vec<Ident> = PARTS
        .iter()
        .filter(|(name, _)| field(name).is_some())
        .map(|(_, kind)| Ident::new(kind, ident.span()))
        .collect();
    let written = if names.is_empty() {
        quote!()
    } else {
        quote! {
            fn validates(__part: #private::Part) -> bool {
                ::std::matches!(__part, #(#private::Part::#kinds)|*)
            }

            #[allow(unreachable_patterns)]
            fn written(
                &self,
                __part: #private::Part,
                __raw: &#private::Value,
            ) -> ::std::option::Option<#private::Value> {
                match __part {
                    #(#private::Part::#kinds => {
                        ::std::option::Option::Some(#private::written(&self.#names, __part, __raw))
                    })*
                    _ => ::std::option::Option::None,
                }
            }
        }
    };
    // Without a part there is nothing to validate, so it works without the validator.
    let read = if names.is_empty() {
        quote!(::std::result::Result::Ok(#built))
    } else {
        quote! {
            let mut __reader = #private::Reader::new(__request);
            #(#reads)*
            __reader.finish()?;

            // Each part is `Some` once `finish()` passed.
            let (#(::std::option::Option::Some(#names),)*) = (#(#names,)*) else {
                return ::std::result::Result::Err(#private::unread());
            };

            ::std::result::Result::Ok(#built)
        }
    };
    let answers = answers.iter().map(|answer| {
        let status = match &answer.status {
            StatusKind::Code(code) => quote!(#private::Status::Code(#code)),
            StatusKind::Range(digit) => quote!(#private::Status::Range(#digit)),
            StatusKind::Default => quote!(#private::Status::Default),
        };
        let schema = match &answer.ty {
            Some(ty) => quote! {
                ::std::option::Option::Some(
                    #private::schema_of::<#ty> as fn(&mut #schemars::SchemaGenerator) -> #schemars::Schema
                )
            },
            None => quote!(::std::option::Option::None),
        };
        let description = match &answer.description {
            Some(text) => quote!(::std::option::Option::Some(#text)),
            None => quote!(::std::option::Option::None),
        };

        quote! {
            #private::Answer { status: #status, schema: #schema, description: #description }
        }
    });

    Ok(quote! {
        #[automatically_derived]
        impl #http::RouteSchema for #ident {
            #(#types)*

            async fn read(
                __request: &#private::RequestParts,
            ) -> ::std::result::Result<Self, #private::Exception> {
                #read
            }

            #(#accessors)*

            #written

            fn describe(__generator: &mut #schemars::SchemaGenerator) -> #private::Parts {
                #private::Parts { #(#described),* }
            }

            fn answers() -> &'static [#private::Answer] {
                const ANSWERS: &[#private::Answer] = &[#(#answers),*];

                ANSWERS
            }
        }
    })
}

enum StatusKind {
    Code(u16),
    Range(u16),
    Default,
}

struct ResponseAttribute {
    status: StatusKind,
    key: String,
    ty: Option<Type>,
    description: Option<LitStr>,
}

impl Parse for ResponseAttribute {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let (status, key) = if input.peek(LitInt) {
            let literal: LitInt = input.parse()?;
            let code: u16 = literal.base10_parse()?;

            if !(100..=599).contains(&code) {
                return Err(Error::new(literal.span(), "a status goes from 100 to 599"));
            }

            (StatusKind::Code(code), code.to_string())
        } else if input.peek(LitStr) {
            let literal: LitStr = input.parse()?;
            let text = literal.value().to_ascii_uppercase();
            let digit = match text.as_bytes() {
                [digit @ b'1'..=b'5', b'X', b'X'] => u16::from(digit - b'0'),
                _ => {
                    return Err(Error::new(
                        literal.span(),
                        "a range of statuses is written as \"2xx\", from \"1xx\" to \"5xx\"",
                    ));
                }
            };

            (StatusKind::Range(digit), text)
        } else {
            let word: Ident = input.parse()?;

            if word != "default" {
                return Err(Error::new(
                    word.span(),
                    "the status is a number, as 201, a range, as \"2xx\", or `default`",
                ));
            }

            (StatusKind::Default, "default".to_string())
        };
        let mut ty = None;
        let mut description = None;

        // `body = Order`, not a bare `Order`: two `#[response(.., Order)]` would be a
        // `clippy::duplicated_attributes` in the project.
        while !input.is_empty() {
            input.parse::<Token![,]>()?;

            if input.is_empty() {
                break;
            }

            let name: Ident = input.parse().map_err(|_| {
                input.error("write `#[response(201, body = Order)]`, `#[response(204)]` or `#[response(404, description = \"..\")]`")
            })?;

            if !input.peek(Token![=]) {
                return Err(Error::new(
                    name.span(),
                    format!(
                        "write the type as `body = {name}`, as `#[response(201, body = Order)]`"
                    ),
                ));
            }

            input.parse::<Token![=]>()?;

            if name == "body" && ty.is_none() {
                ty = Some(input.parse()?);
            } else if name == "description" && description.is_none() {
                description = Some(input.parse()?);
            } else {
                return Err(Error::new(
                    name.span(),
                    "`#[response(..)]` takes a status, then `body = Type` and `description = \"..\"`, once each",
                ));
            }
        }

        Ok(Self {
            status,
            key,
            ty,
            description,
        })
    }
}

fn read_answers(attributes: &[Attribute]) -> syn::Result<Vec<ResponseAttribute>> {
    let mut answers = Vec::new();
    let mut seen = HashSet::new();

    for attribute in attributes
        .iter()
        .filter(|each| each.path().is_ident("response"))
    {
        let answer: ResponseAttribute = attribute.parse_args()?;

        if !seen.insert(answer.key.clone()) {
            return Err(Error::new(
                attribute.span(),
                format!("the status {} has two `#[response(..)]`", answer.key),
            ));
        }

        answers.push(answer);
    }

    Ok(answers)
}
