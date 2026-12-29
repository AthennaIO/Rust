use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{Attribute, Error, Expr, FnArg, ItemFn, Path, Token};

use crate::krate;

/// The options of `#[athenna::test(...)]`.
#[derive(Default)]
struct Options {
    setup: Option<Path>,
    timeout: Option<Expr>,
}

pub(crate) fn expand(attribute: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let options = options(attribute)?;
    let function: ItemFn = syn::parse2(item)?;
    let signature = &function.sig;

    if !signature.generics.params.is_empty() || signature.generics.where_clause.is_some() {
        return Err(Error::new(
            signature.generics.span(),
            "a test cannot be generic",
        ));
    }

    if let Some(receiver) = signature.receiver() {
        return Err(Error::new(receiver.span(), "a test cannot take `self`"));
    }

    let mut cases: Vec<Punctuated<Expr, Token![,]>> = Vec::new();
    let mut attributes: Vec<&Attribute> = Vec::new();

    for attribute in &function.attrs {
        if attribute.path().is_ident("case") {
            cases.push(attribute.parse_args_with(Punctuated::parse_terminated)?);
        } else if attribute.path().is_ident("test") {
            return Err(Error::new(
                attribute.span(),
                "remove `#[test]`: `#[athenna::test]` already writes it",
            ));
        } else {
            attributes.push(attribute);
        }
    }

    let arguments = signature.inputs.len();
    let per_case = cases.first().map_or(0, Punctuated::len);

    if let Some(case) = cases.iter().find(|case| case.len() != per_case) {
        return Err(Error::new(
            case.span(),
            "each `#[case(...)]` needs the same number of values",
        ));
    }

    let receives_setup = match (&options.setup, arguments) {
        (Some(_), count) if count == per_case + 1 => true,
        (_, count) if count == per_case => false,
        (Some(_), _) => {
            return Err(Error::new(
                signature.inputs.span(),
                "the test receives the value of `setup` first, then one argument for each \
                 value of `#[case(...)]`",
            ));
        }
        (None, _) => {
            return Err(Error::new(
                signature.inputs.span(),
                "the test receives one argument for each value of `#[case(...)]`, or the \
                 value of `setup = function`",
            ));
        }
    };

    if let Some(FnArg::Receiver(_)) = signature.inputs.first() {
        return Err(Error::new(signature.span(), "a test cannot take `self`"));
    }

    let test = krate::test();
    let name = &signature.ident;
    let visibility = &function.vis;
    let is_async = signature.asyncness.is_some();

    if cases.is_empty() {
        let inner = inner(&test, &function, &format_ident!("__athenna_test"));
        let run = run(
            &test,
            &options,
            receives_setup,
            is_async,
            &format_ident!("__athenna_test"),
            None,
        );

        return Ok(quote! {
            // Outside of `cargo test`, as in the examples of the docs, it is a function
            // that may be called.
            #[cfg_attr(test, ::core::prelude::v1::test)]
            #[cfg_attr(not(test), allow(dead_code))]
            #(#attributes)*
            #visibility fn #name() {
                #inner
                #run
            }
        });
    }

    // The code of the project stays where it was written, so `super::` and the names it
    // sees do not change. The module only has the tests, which call it.
    let body = format_ident!("__athenna_test_{name}");
    let inner = inner(&test, &function, &body);
    let numbers = 1..=cases.len();
    let shims: Vec<Ident> = numbers
        .clone()
        .map(|number| format_ident!("case_{number}"))
        .collect();
    let runners: Vec<Ident> = numbers
        .map(|number| format_ident!("__athenna_test_{name}_case_{number}"))
        .collect();
    let runs = cases
        .iter()
        .map(|case| run(&test, &options, receives_setup, is_async, &body, Some(case)));
    let attributes = quote!(#(#attributes)*);

    Ok(quote! {
        #[allow(dead_code, non_snake_case)]
        #inner

        #(
            #[doc(hidden)]
            #[allow(dead_code, non_snake_case)]
            fn #runners() {
                #runs
            }
        )*

        #[allow(non_snake_case)]
        #visibility mod #name {
            #(
                #[cfg_attr(test, ::core::prelude::v1::test)]
                #[cfg_attr(not(test), allow(dead_code))]
                #attributes
                pub fn #shims() {
                    super::#runners();
                }
            )*
        }
    })
}

fn options(attribute: TokenStream) -> syn::Result<Options> {
    let mut options = Options::default();
    let parser = syn::meta::parser(|meta| {
        if meta.path.is_ident("setup") {
            options.setup = Some(meta.value()?.parse()?);
            Ok(())
        } else if meta.path.is_ident("timeout") {
            options.timeout = Some(meta.value()?.parse()?);
            Ok(())
        } else {
            Err(meta.error("`#[athenna::test]` takes `setup = function` and `timeout = duration`"))
        }
    });

    syn::parse::Parser::parse2(parser, attribute)?;

    Ok(options)
}

/// The function of the project, with the `assert_eq!` that shows a diff.
fn inner(test: &TokenStream, function: &ItemFn, name: &Ident) -> TokenStream {
    let signature = &function.sig;
    let asyncness = &signature.asyncness;
    let inputs = &signature.inputs;
    let output = &signature.output;
    let block = &function.block;

    quote! {
        #asyncness fn #name(#inputs) #output {
            // In this scope only: from a glob it would be ambiguous with the one of Rust.
            #[allow(unused_imports)]
            use #test::__private::{assert_eq, assert_ne};

            #block
        }
    }
}

/// The body of one `#[test]`: the setup, the function and the timeout. Only an `async`
/// test runs inside a runtime, so a test that is not may start its own.
fn run(
    test: &TokenStream,
    options: &Options,
    receives_setup: bool,
    is_async: bool,
    body: &Ident,
    case: Option<&Punctuated<Expr, Token![,]>>,
) -> TokenStream {
    let outcome = |value: TokenStream, what: &str| {
        quote! {{
            #[allow(unused_imports)]
            use #test::__private::{ViaDebugResult as _, ViaResult as _, ViaValue as _};

            (&&&#test::__private::Outcome::new(#value)).value(#what)
        }}
    };
    let setup = options.setup.as_ref().map(|setup| {
        let value = match is_async {
            true => quote!(#setup().await),
            false => quote!(#test::__private::block_on(#setup())),
        };
        let value = outcome(value, "the setup");

        quote!(let __setup = #value;)
    });
    let mut arguments: Vec<TokenStream> = Vec::new();

    if receives_setup {
        arguments.push(quote!(__setup));
    }

    if let Some(case) = case {
        arguments.extend(case.iter().map(|value| quote!(#value)));
    }

    let discard = match (setup.is_some(), receives_setup) {
        (true, false) => quote!(let _ = __setup;),
        _ => TokenStream::new(),
    };
    let result = match is_async {
        true => outcome(quote!(#body(#(#arguments),*).await), "the test"),
        false => outcome(quote!(#body(#(#arguments),*)), "the test"),
    };
    let steps = quote! {
        #setup
        #discard
        #result;
    };
    let steps = match is_async {
        true => quote!(#test::__private::block_on(async { #steps })),
        false => steps,
    };
    let timeout = match &options.timeout {
        Some(timeout) => quote!(::core::option::Option::Some(#timeout)),
        None => quote!(::core::option::Option::None),
    };

    quote! {
        #test::__private::run(#timeout, || { #steps });
    }
}
