use heck::ToSnakeCase;
use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, Expr, ExprLit, Fields, Ident, ItemFn, ItemStruct, Lit, LitStr, Meta, Result,
    ReturnType, Token, Type,
};

use crate::krate;

/// What is written inside `#[section(...)]`.
enum Kind {
    /// A section of its own, with this key.
    Section(String),
    /// A part of another section. It has no key and is not registered.
    Nested,
}

impl Kind {
    fn parse(arguments: TokenStream, name: &Ident) -> Result<Self> {
        if arguments.is_empty() {
            return Ok(Self::Section(name.to_string().to_snake_case()));
        }

        if let Ok(key) = syn::parse2::<LitStr>(arguments.clone()) {
            check_key(&key)?;

            return Ok(Self::Section(key.value()));
        }

        match syn::parse2::<Ident>(arguments.clone()) {
            Ok(word) if word == "nested" => Ok(Self::Nested),
            _ => Err(Error::new_spanned(
                arguments,
                "write the key, as in `#[section(\"services.billing\")]`, or `#[section(nested)]`",
            )),
        }
    }
}

fn check_key(key: &LitStr) -> Result<()> {
    let text = key.value();
    let is_valid = !text.is_empty()
        && text.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-'))
        });

    match is_valid {
        true => Ok(()),
        false => Err(Error::new_spanned(
            key,
            "a key has names separated by dots, such as `services.billing`",
        )),
    }
}

/// How a time is written in the environment.
enum Unit {
    Seconds,
    Minutes,
    Millis,
}

/// What is written inside `#[env(...)]`.
struct EnvField {
    name: LitStr,
    required: bool,
    default: Option<Expr>,
    unit: Option<Unit>,
    separator: Option<LitStr>,
}

impl Parse for EnvField {
    fn parse(input: ParseStream) -> Result<Self> {
        let name: LitStr = input.parse()?;
        let mut field = Self {
            name,
            required: false,
            default: None,
            unit: None,
            separator: None,
        };

        if field.name.value().is_empty() {
            return Err(Error::new_spanned(&field.name, "the name cannot be empty"));
        }

        while !input.is_empty() {
            input.parse::<Token![,]>()?;

            if input.is_empty() {
                break;
            }

            // `parse_any` also reads the words that Rust reserves, such as `default`.
            let option: Ident = input.call(Ident::parse_any)?;

            match option.to_string().as_str() {
                "required" => field.required = true,
                "seconds" => field.unit = Some(Unit::Seconds),
                "minutes" => field.unit = Some(Unit::Minutes),
                "millis" => field.unit = Some(Unit::Millis),
                "default" => {
                    input.parse::<Token![=]>()?;
                    field.default = Some(input.parse()?);
                }
                "separator" => {
                    input.parse::<Token![=]>()?;
                    field.separator = Some(input.parse()?);
                }
                _ => {
                    return Err(Error::new_spanned(
                        option,
                        "the options are `required`, `default = ...`, `seconds`, `minutes`, \
                         `millis` and `separator = \"...\"`",
                    ));
                }
            }
        }

        if field.required && field.default.is_some() {
            return Err(Error::new_spanned(
                &field.name,
                "a value with a default is never missing, so it cannot be `required`",
            ));
        }

        Ok(field)
    }
}

/// How one field gets its value.
enum Source {
    Env(EnvField),
    /// `#[default]`, or `#[default(value)]`.
    Fixed(Option<Expr>),
    /// No attribute: another section.
    Nested,
}

/// Take our attributes out of a field, and tell where its value comes from.
fn source(attributes: &mut Vec<Attribute>, field_span: Span) -> Result<Source> {
    let mut found = None;
    let mut kept = Vec::with_capacity(attributes.len());

    for attribute in attributes.drain(..) {
        let source = if attribute.path().is_ident("env") {
            Source::Env(attribute.parse_args()?)
        } else if attribute.path().is_ident("default") {
            match &attribute.meta {
                Meta::Path(_) => Source::Fixed(None),
                _ => Source::Fixed(Some(attribute.parse_args()?)),
            }
        } else {
            kept.push(attribute);
            continue;
        };

        if found.is_some() {
            return Err(Error::new(
                field_span,
                "a field takes its value from `#[env]` or from `#[default]`, not from both",
            ));
        }

        found = Some(source);
    }

    *attributes = kept;

    Ok(found.unwrap_or(Source::Nested))
}

/// `#[section]` on a struct.
pub(crate) fn expand(arguments: TokenStream, item: TokenStream) -> Result<TokenStream> {
    let mut item: ItemStruct = syn::parse2(item).map_err(|error| {
        Error::new(
            error.span(),
            "`#[section]` goes on a struct with named fields",
        )
    })?;
    let kind = Kind::parse(arguments, &item.ident)?;
    let config = krate::config();
    let private = quote!(#config::__private);

    if !item.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &item.generics,
            "a section cannot have generics",
        ));
    }

    let Fields::Named(fields) = &mut item.fields else {
        return Err(Error::new_spanned(
            &item.ident,
            "`#[section]` goes on a struct with named fields",
        ));
    };

    let mut values = Vec::new();

    for field in &mut fields.named {
        let span = field.span();
        let source = source(&mut field.attrs, span)?;
        let name = &field.ident;
        let kind = &field.ty;

        let value = value(source, kind, &config)?;

        values.push(quote!(#name: #value));
    }

    let ident = &item.ident;
    let serde = format!("{}", quote!(#private::serde));
    let registration = match kind {
        Kind::Nested => quote!(),
        Kind::Section(key) => {
            let allow = allow_link_section();

            quote! {
            impl #config::ConfigSection for #ident {
                const KEY: &'static str = #key;
            }

            const _: () = {
                #allow
                #[#private::linkme::distributed_slice(#private::SECTIONS)]
                #[linkme(crate = #private::linkme)]
                static REGISTRATION: #private::Registration =
                    #private::Registration::section::<#ident>();
            };
            }
        }
    };

    Ok(quote! {
        #[derive(#private::serde::Serialize, #private::serde::Deserialize)]
        #[serde(crate = #serde)]
        #item

        impl #config::FromEnv for #ident {
            fn from_env() -> Self {
                Self { #(#values),* }
            }
        }

        #registration
    })
}

/// The expression that gives a field its value.
fn value(source: Source, kind: &Type, config: &TokenStream) -> Result<TokenStream> {
    let private = quote!(#config::__private);

    Ok(match source {
        Source::Nested => quote!(<#kind as #config::FromEnv>::from_env()),
        Source::Fixed(None) => quote!(#private::fallback::<#kind>()),
        Source::Fixed(Some(value)) => quote!(#config::DefaultFor::<#kind>::into_default(#value)),
        Source::Env(field) => {
            let name = &field.name;
            let separator = match &field.separator {
                Some(separator) => quote!(#separator),
                None => quote!(","),
            };
            let unit = match field.unit {
                None => quote!(#private::Unit::None),
                Some(Unit::Seconds) => quote!(#private::Unit::Seconds),
                Some(Unit::Minutes) => quote!(#private::Unit::Minutes),
                Some(Unit::Millis) => quote!(#private::Unit::Millis),
            };
            let options = quote!(&#private::Options { separator: #separator, unit: #unit });

            match (field.default, field.required) {
                (Some(default), _) => {
                    let default = match (&default, field.unit.is_some()) {
                        (
                            Expr::Lit(ExprLit {
                                lit: Lit::Int(_) | Lit::Float(_),
                                ..
                            }),
                            true,
                        ) => {
                            quote!(#unit.duration(#default as f64))
                        }
                        _ => quote!(#default),
                    };

                    quote! {
                        #private::with_default::<#kind>(#name, #options, || {
                            #config::DefaultFor::<#kind>::into_default(#default)
                        })
                    }
                }
                (None, true) => quote!(#private::required::<#kind>(#name, #options)),
                (None, false) => quote!(#private::or_fallback::<#kind>(#name, #options)),
            }
        }
    })
}

/// `#[config]` on a function that builds a section with code.
pub(crate) fn expand_function(arguments: TokenStream, item: TokenStream) -> Result<TokenStream> {
    if !arguments.is_empty() {
        return Err(Error::new_spanned(
            arguments,
            "`#[config]` takes no arguments: the key is the one of the section it returns",
        ));
    }

    let function: ItemFn = syn::parse2(item)?;
    let signature = &function.sig;

    if !signature.inputs.is_empty()
        || !signature.generics.params.is_empty()
        || signature.asyncness.is_some()
    {
        return Err(Error::new_spanned(
            signature,
            "a `#[config]` function takes no arguments, has no generics and is not `async`",
        ));
    }

    let ReturnType::Type(_, kind) = &signature.output else {
        return Err(Error::new_spanned(
            signature,
            "a `#[config]` function returns the section it builds",
        ));
    };

    let config = krate::config();
    let private = quote!(#config::__private);
    let name = &signature.ident;
    let build = format_ident!("build");
    let allow = allow_link_section();

    Ok(quote! {
        #function

        const _: () = {
            fn #build() -> #private::Built {
                #private::Built::of::<#kind>(#name)
            }

            #allow
            #[#private::linkme::distributed_slice(#private::SECTIONS)]
            #[linkme(crate = #private::linkme)]
            static REGISTRATION: #private::Registration =
                #private::Registration::function::<#kind>(#build);
        };
    })
}

/// linkme writes `link_section`, which Rust counts as `unsafe`. Rust only reports it in
/// the crate that declares the list, which is `athenna-config`. So only there, and only
/// on this static, it is allowed. The code of a project never gets it.
fn allow_link_section() -> TokenStream {
    match krate::is_config_itself() {
        true => quote!(#[allow(unsafe_code)]),
        false => quote!(),
    }
}
