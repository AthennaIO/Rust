use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, Expr, ExprLit, Fields, GenericArgument, Ident, ItemStruct, Lit, LitStr,
    PathArguments, Token, Type,
};

use crate::krate;

/// The words of `#[command("name", load_app, stay_alive, development, env = "test")]`.
struct Settings {
    name: LitStr,
    load_app: bool,
    stay_alive: bool,
    development: bool,
    env: Option<LitStr>,
}

impl Parse for Settings {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Err(input.error("give the command a name: `#[command(\"account:exempt\")]`"));
        }

        let name: LitStr = input.parse()?;
        let text = name.value();

        if text.is_empty() || text.chars().any(char::is_whitespace) || text.starts_with('-') {
            return Err(Error::new(
                name.span(),
                "the name of a command has no spaces and does not start with `-`, as `account:exempt`",
            ));
        }

        if text == "help" {
            return Err(Error::new(name.span(), "`help` is a command of Athenna"));
        }

        let mut settings = Self {
            name,
            load_app: false,
            stay_alive: false,
            development: false,
            env: None,
        };

        while !input.is_empty() {
            input.parse::<Token![,]>()?;

            if input.is_empty() {
                break;
            }

            let word: Ident = input.parse()?;

            match word.to_string().as_str() {
                "load_app" => settings.load_app = true,
                "stay_alive" => settings.stay_alive = true,
                "development" => settings.development = true,
                "env" => {
                    input.parse::<Token![=]>()?;
                    settings.env = Some(input.parse()?);
                }
                _ => {
                    return Err(Error::new(
                        word.span(),
                        "use `load_app`, `stay_alive`, `development` or `env = \"test\"`",
                    ));
                }
            }
        }

        Ok(settings)
    }
}

/// `#[argument(...)]` or `#[opt(...)]` on a field.
#[derive(Default)]
struct Input {
    name: Option<LitStr>,
    short: Option<char>,
    default: Option<(String, Span)>,
}

impl Input {
    fn parse(attribute: &Attribute, is_option: bool) -> syn::Result<Self> {
        let mut input = Self::default();

        if matches!(attribute.meta, syn::Meta::Path(_)) {
            return Ok(input);
        }

        attribute.parse_nested_meta(|meta| {
            let word = meta
                .path
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();

            match word.as_str() {
                "name" => input.name = Some(meta.value()?.parse()?),
                "short" if is_option => input.short = Some(short(&meta.value()?.parse()?)?),
                "default" => {
                    let value: Expr = meta.value()?.parse()?;

                    input.default = Some((default(&value)?, value.span()));
                }
                _ if is_option => {
                    return Err(meta
                        .error("use `short = 'r'`, `name = \"other\"` or `default = \"value\"`"));
                }
                _ => return Err(meta.error("use `name = \"other\"` or `default = \"value\"`")),
            }

            Ok(())
        })?;

        Ok(input)
    }
}

/// The letter of `short = 'r'`.
fn short(value: &Expr) -> syn::Result<char> {
    let letter = match value {
        Expr::Lit(ExprLit {
            lit: Lit::Char(letter),
            ..
        }) => Some(letter.value()),
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => {
            let text = text.value();
            let mut chars = text.chars();

            chars.next().filter(|_| chars.next().is_none())
        }
        _ => None,
    };

    match letter {
        Some(letter) if letter.is_ascii_alphanumeric() => Ok(letter),
        _ => Err(Error::new(
            value.span(),
            "a short option has one letter, as `short = 'a'`",
        )),
    }
}

/// The text of `default = "info"`, `default = 10` or `default = 1.5`.
fn default(value: &Expr) -> syn::Result<String> {
    match value {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Ok(text.value()),
        Expr::Lit(ExprLit {
            lit: Lit::Int(number),
            ..
        }) => Ok(number.base10_digits().to_string()),
        Expr::Lit(ExprLit {
            lit: Lit::Float(number),
            ..
        }) => Ok(number.base10_digits().to_string()),
        Expr::Unary(syn::ExprUnary {
            op: syn::UnOp::Neg(_),
            expr,
            ..
        }) => Ok(format!("-{}", default(expr)?)),
        _ => Err(Error::new(
            value.span(),
            "the default is a text or a number, as `default = \"info\"` or `default = 10`",
        )),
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

        let word: Ident = input.parse()?;

        if word != "default" {
            return Err(Error::new(
                word.span(),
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

/// How a field is read.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// `T`: one value.
    Single,
    /// `Option<T>`: one value that may be missing.
    Optional,
    /// `Vec<T>`: many values.
    Many,
    /// `bool`: an option without a value.
    Flag,
}

impl Shape {
    fn of(ty: &Type) -> (Self, Type) {
        if let Type::Path(path) = ty
            && path.qself.is_none()
            && let Some(last) = path.path.segments.last()
        {
            if last.ident == "bool" && path.path.segments.len() == 1 {
                return (Self::Flag, ty.clone());
            }

            if let PathArguments::AngleBracketed(generics) = &last.arguments
                && generics.args.len() == 1
                && let Some(GenericArgument::Type(inner)) = generics.args.first()
            {
                if last.ident == "Option" {
                    return (Self::Optional, inner.clone());
                }

                if last.ident == "Vec" {
                    return (Self::Many, inner.clone());
                }
            }
        }

        (Self::Single, ty.clone())
    }

    fn tokens(self, private: &TokenStream) -> TokenStream {
        match self {
            Self::Single => quote!(#private::Shape::Single),
            Self::Optional => quote!(#private::Shape::Optional),
            Self::Many => quote!(#private::Shape::Many),
            Self::Flag => quote!(#private::Shape::Flag),
        }
    }
}

/// What a field of the command is.
enum Role {
    Argument(Input),
    Opt(Input),
    Value(Value),
    State,
}

/// A field with `#[argument]` or `#[opt]`, ready to be written.
struct Read {
    index: usize,
    ident: Ident,
    name: String,
    description: String,
    shape: Shape,
    inner: Type,
    ty: Type,
    short: Option<char>,
    default: Option<String>,
    is_option: bool,
}

pub(crate) fn expand(attribute: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let settings: Settings = syn::parse2(attribute)?;
    let mut item: ItemStruct = syn::parse2(item)
        .map_err(|error| Error::new(error.span(), "`#[command]` goes on a struct"))?;

    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            "a command cannot be generic",
        ));
    }

    if matches!(item.fields, Fields::Unnamed(_)) {
        return Err(Error::new(
            item.fields.span(),
            "a command has named fields, as `struct Greet { name: String }`",
        ));
    }

    let artisan = krate::artisan();
    let private = quote!(#artisan::__private);
    let name = item.ident.clone();
    let description = description(&item.attrs);
    let mut reads = Vec::new();
    let mut states = Vec::new();

    for (index, field) in item.fields.iter_mut().enumerate() {
        let Some(ident) = field.ident.clone() else {
            continue;
        };
        let role = role(&field.attrs)?;

        field.attrs.retain(|attribute| {
            !["argument", "opt", "value"]
                .iter()
                .any(|word| attribute.path().is_ident(word))
        });

        let ty = field.ty.clone();

        match role {
            Role::Argument(input) => {
                reads.push(read(index, &ident, &field.attrs, &ty, input, false)?)
            }
            Role::Opt(input) => reads.push(read(index, &ident, &field.attrs, &ty, input, true)?),
            Role::Value(value) => {
                let key = &value.key;
                let default = match &value.default {
                    Some(default) => {
                        quote!(#private::config::DefaultFor::<#ty>::into_default(#default))
                    }
                    None => quote!(#private::config::__private::fallback::<#ty>()),
                };

                states.push((
                    ident,
                    quote!(#private::config::__private::value_or::<#ty>(#key, || #default)),
                ));
            }
            Role::State => states.push((ident, quote!(#private::state::<#ty>()))),
        }
    }

    check(&reads)?;

    let readers: Vec<_> = reads.iter().map(|read| reader(read, &private)).collect();
    let helpers: Vec<_> = reads.iter().map(|read| helpers(read, &private)).collect();
    let arguments = reads
        .iter()
        .filter(|read| !read.is_option)
        .map(|read| spec(read, &private));
    let options = reads
        .iter()
        .filter(|read| read.is_option)
        .map(|read| spec(read, &private));
    let runs = reads.iter().map(|read| {
        let ident = &read.ident;
        let reader = format_ident!("read_{}", read.index);
        let field = field(read, &private);
        let default = optional_text(read.default.as_deref());

        let value = match read.shape {
            Shape::Single => quote!(#private::single(&input, #field, #default, #reader)?),
            Shape::Optional => quote!(#private::optional(&input, #field, #reader)?),
            Shape::Many => quote!(#private::many(&input, #field, #reader)?),
            Shape::Flag => quote!(#private::flag(&input, #field)),
        };

        quote!(#ident: #value)
    });
    let blanks = reads.iter().map(|read| {
        let ident = &read.ident;
        let ty = &read.ty;
        let reader = format_ident!("read_{}", read.index);

        match &read.default {
            Some(default) => quote!(#ident: #private::blank_or::<#ty>(#default, #reader)),
            None => quote!(#ident: #private::blank::<#ty>()),
        }
    });
    let state_runs = states.iter().map(|(ident, init)| quote!(#ident: #init));
    let state_blanks = state_runs.clone();
    let command = settings.name.value();
    let load_app = settings.load_app;
    let stay_alive = settings.stay_alive;
    let env = optional_text(settings.env.as_ref().map(LitStr::value).as_deref());
    let allow = krate::allow_link_section();
    let development = settings
        .development
        .then(|| quote!(#[cfg(debug_assertions)]));
    let runs: Vec<_> = runs.collect();
    let blanks: Vec<_> = blanks.collect();
    let state_runs: Vec<_> = state_runs.collect();
    let state_blanks: Vec<_> = state_blanks.collect();

    Ok(quote! {
        #item

        impl ::core::ops::Deref for #name {
            type Target = #artisan::Context;

            /// The `logger` of every command.
            fn deref(&self) -> &Self::Target {
                #artisan::Context::shared()
            }
        }

        impl ::core::default::Default for #name {
            /// The command with the defaults of its arguments and options, and its
            /// services, as a test builds it.
            fn default() -> Self {
                #[allow(unused_imports)]
                use #private::{ReadEnum as _, ReadNumber as _, ReadText as _, ReadInto as _};

                #(#readers)*

                Self {
                    #(#blanks,)*
                    #(#state_blanks,)*
                }
            }
        }

        #development
        const _: () = {
            #[allow(unused_imports)]
            use #private::{ChoicesOf as _, ReadEnum as _, ReadNumber as _, ReadText as _, ReadInto as _};

            #allow
            #[#private::linkme::distributed_slice(#private::COMMANDS)]
            #[linkme(crate = #private::linkme)]
            static REGISTRATION: #private::Registration = #private::Registration {
                spec: &#private::Spec {
                    name: #command,
                    description: #description,
                    arguments: &[#(#arguments),*],
                    options: &[#(#options),*],
                    load_app: #load_app,
                    stay_alive: #stay_alive,
                    env: #env,
                },
                path: ::core::any::type_name::<#name>,
                run,
            };

            #(#readers)*
            #(#helpers)*

            fn run(input: #private::Input) -> #private::Running {
                ::std::boxed::Box::pin(async move {
                    let mut command = #name {
                        #(#runs,)*
                        #(#state_runs,)*
                    };

                    #artisan::Command::handle(&mut command).await
                })
            }
        };
    })
}

/// Find `#[argument]`, `#[opt]` or `#[value]` on a field.
fn role(attributes: &[Attribute]) -> syn::Result<Role> {
    let mut found = Role::State;
    let mut count = 0;

    for attribute in attributes {
        if attribute.path().is_ident("argument") {
            found = Role::Argument(Input::parse(attribute, false)?);
        } else if attribute.path().is_ident("opt") {
            found = Role::Opt(Input::parse(attribute, true)?);
        } else if attribute.path().is_ident("value") {
            found = Role::Value(attribute.parse_args()?);
        } else {
            continue;
        }

        count += 1;

        if count > 1 {
            return Err(Error::new(
                attribute.span(),
                "a field has one of `#[argument]`, `#[opt]` or `#[value]`",
            ));
        }
    }

    Ok(found)
}

fn read(
    index: usize,
    ident: &Ident,
    attributes: &[Attribute],
    ty: &Type,
    input: Input,
    is_option: bool,
) -> syn::Result<Read> {
    let (shape, inner) = Shape::of(ty);
    let name = input.name.as_ref().map_or_else(
        || ident.unraw().to_string().replace('_', "-"),
        LitStr::value,
    );

    if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_whitespace) {
        let span = input
            .name
            .as_ref()
            .map_or_else(|| ident.span(), LitStr::span);

        return Err(Error::new(
            span,
            "a name has no spaces and does not start with `-`",
        ));
    }

    let what = if is_option {
        "an option"
    } else {
        "an argument"
    };

    if let Some((_, span)) = &input.default {
        let problem = match shape {
            Shape::Flag => {
                Some("a flag is `false` until it is given, so it has no default".to_string())
            }
            Shape::Optional => Some(format!(
                "{what} of type `Option` has no default: use the type inside it"
            )),
            Shape::Many => Some(format!("{what} of type `Vec` has no default")),
            Shape::Single => None,
        };

        if let Some(problem) = problem {
            return Err(Error::new(*span, problem));
        }
    }

    if !is_option && shape == Shape::Flag {
        return Err(Error::new(
            ty.span(),
            "an argument cannot be a `bool`: use `#[opt]`",
        ));
    }

    if is_option && shape == Shape::Single && input.default.is_none() {
        return Err(Error::new(
            ty.span(),
            "an option needs `default = ...`, or the type `Option<...>` when it may be missing",
        ));
    }

    if is_option && ["help", "version", "env"].contains(&name.as_str()) {
        return Err(Error::new(
            ident.span(),
            format!("`--{name}` is an option of Athenna"),
        ));
    }

    if input
        .short
        .is_some_and(|short| short == 'h' || short == 'v')
    {
        return Err(Error::new(
            ident.span(),
            "`-h` and `-v` are options of Athenna",
        ));
    }

    Ok(Read {
        index,
        ident: ident.clone(),
        name,
        description: description(attributes),
        shape,
        inner,
        ty: ty.clone(),
        short: input.short,
        default: input.default.map(|(text, _)| text),
        is_option,
    })
}

/// The order of the arguments and the names, which a project sees only when it runs.
fn check(reads: &[Read]) -> syn::Result<()> {
    let mut optional = false;
    let mut many = false;

    for read in reads.iter().filter(|read| !read.is_option) {
        if many {
            return Err(Error::new(
                read.ident.span(),
                "an argument of type `Vec` takes the rest, so it is the last one",
            ));
        }

        let is_optional = read.shape == Shape::Optional || read.default.is_some();

        if optional && read.shape == Shape::Single && !is_optional {
            return Err(Error::new(
                read.ident.span(),
                "a required argument cannot come after an optional one",
            ));
        }

        optional |= is_optional || read.shape == Shape::Many;
        many |= read.shape == Shape::Many;
    }

    for (index, read) in reads.iter().enumerate() {
        for other in &reads[..index] {
            if other.is_option == read.is_option && other.name == read.name {
                return Err(Error::new(
                    read.ident.span(),
                    format!("`{}` has another field with the same name", read.name),
                ));
            }

            if read.short.is_some() && other.short == read.short {
                return Err(Error::new(
                    read.ident.span(),
                    "another option has the same short letter",
                ));
            }
        }
    }

    Ok(())
}

/// The function that converts a text to the type of the field, with a message that never
/// has the text.
fn reader(read: &Read, private: &TokenStream) -> TokenStream {
    let reader = format_ident!("read_{}", read.index);
    let inner = &read.inner;

    quote! {
        #[allow(clippy::needless_borrow)]
        fn #reader(text: &str) -> ::core::result::Result<#inner, #private::Problem> {
            (&&&#private::Reader::<#inner>::new()).read(text)
        }
    }
}

fn spec(read: &Read, private: &TokenStream) -> TokenStream {
    let name = &read.name;
    let description = &read.description;
    let shape = read.shape.tokens(private);
    let short = match read.short {
        Some(short) => quote!(::core::option::Option::Some(#short)),
        None => quote!(::core::option::Option::None),
    };
    let default = optional_text(read.default.as_deref());
    let choices = format_ident!("choices_{}", read.index);
    let check = format_ident!("check_{}", read.index);

    quote! {
        #private::Field {
            name: #name,
            description: #description,
            shape: #shape,
            short: #short,
            default: #default,
            choices: #choices,
            check: #check,
        }
    }
}

/// The functions that a `Field` points to: its choices, and the check of a text.
fn helpers(read: &Read, private: &TokenStream) -> TokenStream {
    let inner = &read.inner;
    let reader = format_ident!("read_{}", read.index);
    let choices = format_ident!("choices_{}", read.index);
    let check = format_ident!("check_{}", read.index);

    quote! {
        fn #choices() -> ::std::vec::Vec<&'static str> {
            (&#private::Reader::<#inner>::new()).choices()
        }

        fn #check(text: &str) -> ::core::option::Option<#private::Problem> {
            #private::problem(text, #reader)
        }
    }
}

fn field(read: &Read, private: &TokenStream) -> TokenStream {
    let name = &read.name;

    if read.is_option {
        quote!(#private::Name::Option(#name))
    } else {
        quote!(#private::Name::Argument(#name))
    }
}

fn optional_text(text: Option<&str>) -> TokenStream {
    match text {
        Some(text) => quote!(::core::option::Option::Some(#text)),
        None => quote!(::core::option::Option::None),
    }
}

/// The first paragraph of the `///` of an item, in one line.
fn description(attributes: &[Attribute]) -> String {
    let mut lines = Vec::new();

    for attribute in attributes {
        if !attribute.path().is_ident("doc") {
            continue;
        }

        if let syn::Meta::NameValue(pair) = &attribute.meta
            && let Expr::Lit(ExprLit {
                lit: Lit::Str(text),
                ..
            }) = &pair.value
        {
            let line = text.value().trim().to_string();

            if line.is_empty() {
                if !lines.is_empty() {
                    break;
                }

                continue;
            }

            lines.push(line);
        }
    }

    lines.join(" ")
}
