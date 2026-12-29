use proc_macro2::{Ident, Span, TokenStream, TokenTree};
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, FnArg, GenericParam, ImplItem, ImplItemFn, ItemImpl, Pat, ReturnType, Type,
    parse_quote,
};

use crate::krate;

/// A method that a test can replace.
struct Method {
    name: Ident,
    /// The type it returns, with `Self` written as the name of the type.
    output: TokenStream,
    /// The name of each argument, for the methods that the macro writes.
    names: Vec<Ident>,
    /// The type of each argument, as the answer of `returns_with()` receives it. `None`
    /// when an argument has no name, so the answer receives nothing.
    arguments: Option<Vec<TokenStream>>,
    /// The `#[cfg]` of the method, which every item written for it repeats.
    cfgs: Vec<Attribute>,
}

/// A method that a test cannot replace, and why.
struct Skipped {
    name: Ident,
    reason: &'static str,
    cfgs: Vec<Attribute>,
}

/// `#[service]` on an `impl`: each method checks first if a test replaced it.
///
/// The check is inside `__hook!`, which only writes it when `athenna-ioc` has the feature
/// `testing`. The tests of a project turn it on, so a normal build has no trace of it.
pub(crate) fn expand(mut item: ItemImpl) -> syn::Result<TokenStream> {
    if item.trait_.is_some() {
        return Err(Error::new(
            item.span(),
            "put `#[service]` on the `impl` of the type itself, not on the `impl` of a trait",
        ));
    }

    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            "a service cannot be generic",
        ));
    }

    let ioc = krate::ioc();
    let self_ty = item.self_ty.as_ref().clone();
    let Some(type_name) = last_ident(&self_ty) else {
        return Err(Error::new(
            self_ty.span(),
            "`#[service]` goes on the `impl` of a struct",
        ));
    };
    let mut methods = Vec::new();
    let mut skipped = Vec::new();

    for member in &mut item.items {
        if let ImplItem::Fn(function) = member {
            let text_only = take_text_only(function)?;

            let cfgs: Vec<Attribute> = function
                .attrs
                .iter()
                .filter(|attribute| attribute.path().is_ident("cfg"))
                .cloned()
                .collect();

            match hook(&ioc, &self_ty, function, &text_only) {
                Ok(method) => methods.push(Method { cfgs, ..method }),
                Err(reason) => skipped.push(Skipped {
                    name: function.sig.ident.clone(),
                    reason,
                    cfgs,
                }),
            }
        }
    }

    let mock = format_ident!("{type_name}Mock");
    let type_doc = format!("The methods of `{type_name}` that a test can replace.");
    let replaceable = methods
        .iter()
        .map(|method| replaceable(&ioc, &self_ty, &type_name, method));
    let skipped_names = skipped.iter().map(|method| &method.name);
    let skipped_cfgs = skipped.iter().map(|method| &method.cfgs);
    let skipped_notes = skipped.iter().map(|method| {
        format!(
            "`{type_name}::{}` cannot be replaced in a test, because {}. Replace the whole \
             service with `Ioc::instance()`.",
            method.name, method.reason
        )
    });
    let (getters, types): (Vec<_>, Vec<_>) = replaceable.unzip();
    // In every build, so a second `#[service]` on an `impl` of the type fails at once, and
    // not only in the tests, where the second `mock()` would collide with the first.
    let only_once = quote_spanned! {self_ty.span()=>
        #[doc(hidden)]
        impl #self_ty {
            #[allow(dead_code, non_snake_case)]
            fn __only_one_impl_of_a_type_can_have_the_attribute_service() {}
        }
    };

    Ok(quote! {
        #item

        #only_once

        #ioc::__hook! {
            impl #self_ty {
                /// Replace the methods of this type in a test.
                #[allow(dead_code)]
                pub fn mock() -> #mock {
                    #mock
                }
            }

            #[doc = #type_doc]
            #[allow(dead_code, private_interfaces)]
            pub struct #mock;

            #[allow(dead_code, private_interfaces)]
            impl #mock {
                #(#getters)*

                #(
                    #(#skipped_cfgs)*
                    #[doc = #skipped_notes]
                    #[deprecated(note = #skipped_notes)]
                    pub fn #skipped_names(&self) -> #ioc::mock::NotReplaceable {
                        #ioc::mock::NotReplaceable
                    }
                )*
            }

            #(#types)*
        }
    })
}

/// The method of `TypeMock` that starts the mock, and the two types it returns: one to
/// give the answer, one to check the calls.
fn replaceable(
    ioc: &TokenStream,
    self_ty: &Type,
    type_name: &Ident,
    method: &Method,
) -> (TokenStream, TokenStream) {
    let name = &method.name;
    let output = &method.output;
    let camel = camel_case(&name.to_string());
    let when = format_ident!("{type_name}Mock{camel}");
    let calls = format_ident!("{type_name}Mock{camel}Calls");
    let label = format!("{type_name}::{name}");
    let names = &method.names;
    let times = unique(names, "times");
    let getter_doc = format!("Replace `{label}` in this test.");
    let when_doc = format!("The mock of `{label}`: give it an answer.");
    let calls_doc = format!("The calls of `{label}`: check them at the end of the test.");
    let cfgs = &method.cfgs;
    let getter = quote! {
        #(#cfgs)*
        #[doc = #getter_doc]
        pub fn #name(&self) -> #when {
            #when(#ioc::__private::mock::when(
                #ioc::__private::mock::id_of(&<#self_ty>::#name),
                #label,
            ))
        }
    };
    let returns_with = match &method.arguments {
        Some(arguments) => quote! {
            /// Answer with what the function returns. It receives the arguments of the
            /// call.
            pub fn returns_with(
                &self,
                answer: impl Fn(#(#arguments),*) -> #output + Send + Sync + 'static,
            ) -> #calls {
                let answer: ::std::boxed::Box<dyn Fn(#(#arguments),*) -> #output + Send + Sync> =
                    ::std::boxed::Box::new(answer);

                self.0.__returns_with_arguments(::std::sync::Arc::new(answer))
            }
        },
        None => quote! {
            /// Answer with what the function returns. An
            /// argument of the method has no name, so the function receives nothing.
            pub fn returns_with(
                &self,
                answer: impl Fn() -> #output + Send + Sync + 'static,
            ) -> #calls {
                self.0.__returns_with(answer)
            }
        },
    };
    let types = quote! {
        #(#cfgs)*
        #[doc = #when_doc]
        #[allow(dead_code, private_interfaces)]
        pub struct #when(#ioc::mock::When<#output, #calls>);

        // The methods are written here, and not reached with `Deref`: an `impl` of a trait
        // cannot name a private type of the project, and the answer may be one.
        #(#cfgs)*
        #[allow(dead_code, private_interfaces, clippy::too_many_arguments)]
        impl #when {
            /// Answer with this value.
            pub fn returns(&self, value: #output) -> #calls
            where
                // `for<'__mock>` keeps the bound for the call, for a type without `Clone`.
                for<'__mock> #output: ::core::clone::Clone + Send + Sync,
            {
                self.0.returns(value)
            }

            /// Answer with `Ok(value)`.
            pub fn resolve<T>(&self, value: T) -> #calls
            where
                #ioc::mock::When<#output, #calls>: #ioc::mock::Resolve<T, #calls>,
            {
                #ioc::mock::Resolve::resolve(&self.0, value)
            }

            /// Answer with `Err(error)`.
            pub fn reject<E>(&self, error: E) -> #calls
            where
                #ioc::mock::When<#output, #calls>: #ioc::mock::Reject<E, #calls>,
            {
                #ioc::mock::Reject::reject(&self.0, error)
            }

            /// Keep the method as it is, and only watch its calls.
            pub fn spy(&self) -> #calls {
                self.0.spy()
            }

            /// The calls of the method, without changing its answer.
            #[doc(hidden)]
            pub fn __calls(&self) -> #calls {
                self.0.__calls()
            }

            #returns_with

            /// The same mock, for one call only. The first call is 1. With
            /// `with_args()`, it counts only the calls with those arguments.
            ///
            /// # Panics
            ///
            /// When the number is 0.
            #[must_use]
            pub fn on_call(&self, number: usize) -> Self {
                Self(self.0.__on_call(number))
            }

            /// The same mock, for the first call only.
            #[must_use]
            pub fn on_first_call(&self) -> Self {
                self.on_call(1)
            }

            /// The same mock, for the second call only.
            #[must_use]
            pub fn on_second_call(&self) -> Self {
                self.on_call(2)
            }

            /// The same mock, for the third call only.
            #[must_use]
            pub fn on_third_call(&self) -> Self {
                self.on_call(3)
            }

            /// The same mock, for the calls with these arguments. They are compared as
            /// `{:?}` writes them, and `Match::any()` takes any value.
            #[must_use]
            pub fn with_args(&self, #(#names: impl #ioc::mock::IntoArg),*) -> Self {
                Self(self.0.__with_args(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]))
            }
        }

        #[doc = #calls_doc]
        #(#cfgs)*
        #[allow(dead_code, private_interfaces)]
        #[derive(Clone)]
        pub struct #calls(#ioc::mock::Calls);

        #(#cfgs)*
        impl ::core::convert::From<#ioc::mock::Calls> for #calls {
            fn from(calls: #ioc::mock::Calls) -> Self {
                Self(calls)
            }
        }

        #(#cfgs)*
        impl ::core::ops::Deref for #calls {
            type Target = #ioc::mock::Calls;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        #(#cfgs)*
        #[allow(dead_code, private_interfaces, clippy::too_many_arguments)]
        impl #calls {
            /// Fail the test unless a call had these arguments.
            /// They are compared as `{:?}` writes them, and `Match::any()` takes any value.
            #[track_caller]
            pub fn assert_called_with(&self, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_called_with(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }

            /// Fail the test unless the method was called once, with these arguments.
            #[track_caller]
            pub fn assert_called_once_with(&self, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_called_once_with(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }

            /// Fail the test unless the method was called this many times, and a call had
            /// these arguments.
            #[track_caller]
            pub fn assert_called_times_with(&self, #times: usize, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_called_times_with(#times, ::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }

            /// Fail the test if a call had these arguments.
            #[track_caller]
            pub fn assert_not_called_with(&self, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_not_called_with(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }

            /// The same as `assert_called_with()`: `Match::any()` works in both.
            #[track_caller]
            pub fn assert_called_with_match(&self, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_called_with(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }

            /// The same as `assert_not_called_with()`: `Match::any()` works in both.
            #[track_caller]
            pub fn assert_not_called_with_match(&self, #(#names: impl #ioc::mock::IntoArg),*) {
                self.0.__assert_not_called_with(::std::vec![#(#ioc::mock::IntoArg::into_arg(#names)),*]);
            }
        }
    };

    (getter, types)
}

/// Remove `#[mock(text)]` from the arguments, and say which ones had it.
fn take_text_only(function: &mut ImplItemFn) -> syn::Result<Vec<bool>> {
    let mut found = Vec::new();

    for input in &mut function.sig.inputs {
        let FnArg::Typed(typed) = input else {
            continue;
        };
        let mut text_only = false;
        let mut kept: Vec<Attribute> = Vec::new();

        for attribute in typed.attrs.drain(..) {
            if attribute.path().is_ident("mock") {
                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("text") {
                        text_only = true;
                        Ok(())
                    } else {
                        Err(meta.error("only `#[mock(text)]` exists"))
                    }
                })?;
            } else {
                kept.push(attribute);
            }
        }

        typed.attrs = kept;
        found.push(text_only);
    }

    Ok(found)
}

/// Write the check at the start of the method, when a test can replace it.
fn hook(
    ioc: &TokenStream,
    self_ty: &Type,
    function: &mut ImplItemFn,
    text_only: &[bool],
) -> Result<Method, &'static str> {
    let signature = &function.sig;

    if signature.constness.is_some() {
        return Err("it is a `const fn`");
    }

    if signature.abi.is_some() || signature.variadic.is_some() {
        return Err("it is an `extern` function");
    }

    // Lifetimes without bounds are fine: the function is still one function.
    let only_free_lifetimes = signature.generics.where_clause.is_none()
        && signature.generics.params.iter().all(
            |param| matches!(param, GenericParam::Lifetime(lifetime) if lifetime.bounds.is_empty()),
        );

    if !only_free_lifetimes {
        return Err("it is generic");
    }

    let mut texts = Vec::new();
    let mut keeps = Vec::new();
    let mut names = Vec::new();
    let mut arguments = Vec::new();
    let mut idents = Vec::new();
    let mut all_named = true;

    for (index, typed) in signature
        .inputs
        .iter()
        .filter_map(|input| match input {
            FnArg::Typed(typed) => Some(typed),
            FnArg::Receiver(_) => None,
        })
        .enumerate()
    {
        if has_impl(&typed.ty) {
            return Err("an argument is `impl Trait`, so it is generic");
        }

        arguments.push(replace_self(
            unnamed_lifetimes(typed.ty.to_token_stream()),
            self_ty,
        ));

        // A pattern such as `_` or `(a, b)` has no name to write.
        let ident = match typed.pat.as_ref() {
            Pat::Ident(pattern) if pattern.by_ref.is_none() && pattern.subpat.is_none() => {
                Some(pattern.ident.clone())
            }
            _ => None,
        };

        let Some(ident) = ident else {
            all_named = false;
            texts.push(quote!(::core::option::Option::None));
            keeps.push(quote!(::core::option::Option::None));
            names.push(format_ident!("arg{index}"));
            continue;
        };

        let span = typed.ty.span();

        texts.push(quote!((&&#ioc::__private::mock::Text(&#ident)).text()));
        keeps.push(
            match (
                text_only.get(index).copied().unwrap_or(false),
                typed.ty.as_ref(),
            ) {
                (true, _) => quote!(::core::option::Option::None),
                (false, Type::Reference(reference)) if !has_lifetime(&reference.elem) => {
                    quote_spanned!(span=> (&&#ioc::__private::mock::Borrowed(&*#ident)).keep())
                }
                (false, ty) if !has_lifetime(ty) => {
                    quote_spanned!(span=> (&&#ioc::__private::mock::Owned(&#ident)).keep())
                }
                // A copy of a type that borrows could not live after the call.
                (false, _) => quote!(::core::option::Option::None),
            },
        );
        names.push(ident.clone());
        idents.push(ident);
    }

    let output: Type = match &signature.output {
        ReturnType::Default => parse_quote!(()),
        ReturnType::Type(_, ty) => ty.as_ref().clone(),
    };

    // A stored answer cannot borrow from the call, nor be an opaque type.
    if borrows_or_hides(output.to_token_stream()) {
        return Err("it returns a reference or `impl Trait`");
    }

    let name = signature.ident.clone();
    let output = replace_self(output.to_token_stream(), self_ty);
    // A copy of what the call returned, when its type has `Clone`.
    let keep_value = quote! {
        {
            #[allow(unused_imports)]
            use #ioc::__private::mock::{KeepClone as _, KeepNothing as _};

            (&&#ioc::__private::mock::Owned(&__athenna_value)).keep()
        }
    };
    let with_arguments = match all_named {
        true => quote! {
            if let ::core::option::Option::Some(__athenna_answer) = __athenna_answer.downcast_ref::<
                ::std::boxed::Box<dyn Fn(#(#arguments),*) -> #output + Send + Sync>,
            >() {
                let __athenna_value = __athenna_answer(#(#idents),*);

                __athenna_returned.set(#keep_value);

                return __athenna_value;
            }
        },
        false => quote!(let _ = __athenna_answer;),
    };
    let check = quote! {
        #ioc::__hook! {
            // The names start with `__athenna_`, so they never hide an argument.
            let __athenna_returned = match #ioc::__private::mock::intercept::<#output>(
                #ioc::__private::mock::id_of(&Self::#name),
                || {
                    #[allow(unused_imports)]
                    use #ioc::__private::mock::{
                        KeepClone as _, KeepNothing as _, KeepOwned as _, ViaDebug as _,
                        ViaNothing as _,
                    };

                    (::std::vec![#(#keeps),*], ::std::vec![#(#texts),*])
                },
            ) {
                ::core::option::Option::None => ::core::option::Option::None,
                ::core::option::Option::Some(#ioc::__private::mock::Reply::Value(
                    __athenna_value,
                    __athenna_returned,
                )) => {
                    __athenna_returned.set(#keep_value);

                    return __athenna_value;
                }
                ::core::option::Option::Some(#ioc::__private::mock::Reply::WithArguments(
                    __athenna_answer,
                    __athenna_returned,
                )) => {
                    #with_arguments

                    ::core::option::Option::Some(__athenna_returned)
                }
                ::core::option::Option::Some(#ioc::__private::mock::Reply::Itself(
                    __athenna_returned,
                )) => ::core::option::Option::Some(__athenna_returned),
            };
        }
    };
    let block = &function.block;
    // The body runs inside a closure, or an `async` block, so a `return` or a `?` inside
    // it gives the value that the mock keeps.
    let run = match signature.asyncness.is_some() {
        true => quote! {
            #ioc::__private::mock::output::<#output, _>(async #block).await
        },
        false => quote! {
            (|| -> #output #block)()
        },
    };
    let body = quote! {
        {
            #check

            #ioc::__body!(
                hooked: {
                    #[allow(clippy::let_unit_value, clippy::redundant_closure_call)]
                    let __athenna_value = #run;

                    if let ::core::option::Option::Some(__athenna_returned) = __athenna_returned {
                        __athenna_returned.set(#keep_value);
                    }

                    __athenna_value
                }
                plain: #block
            )
        }
    };

    function.block = syn::parse2(body).map_err(|_| "its body could not be wrapped")?;

    Ok(Method {
        name,
        output,
        names,
        arguments: all_named.then_some(arguments),
        cfgs: Vec::new(),
    })
}

fn last_ident(ty: &Type) -> Option<Ident> {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .map(|segment| segment.ident.clone()),
        _ => None,
    }
}

/// `find_by_email` becomes `FindByEmail`.
fn camel_case(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut letters = part.chars();

            match letters.next() {
                Some(first) => first.to_uppercase().chain(letters).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}

/// A name that is not one of the arguments.
fn unique(names: &[Ident], wanted: &str) -> Ident {
    let mut name = wanted.to_string();

    while names.iter().any(|existing| existing == name.as_str()) {
        name.push('_');
    }

    Ident::new(&name, Span::call_site())
}

fn has_impl(ty: &Type) -> bool {
    contains(
        ty.to_token_stream(),
        &|tree| matches!(tree, TokenTree::Ident(ident) if ident == "impl"),
    )
}

/// A type that may borrow: a reference, a lifetime, `Cow`, `impl Trait` or `dyn Trait`.
fn has_lifetime(ty: &Type) -> bool {
    contains(ty.to_token_stream(), &|tree| match tree {
        TokenTree::Punct(punct) => punct.as_char() == '&' || punct.as_char() == '\'',
        TokenTree::Ident(ident) => ident == "impl" || ident == "dyn" || ident == "Cow",
        _ => false,
    })
}

/// A reference, a lifetime or `impl Trait`.
fn borrows_or_hides(tokens: TokenStream) -> bool {
    contains(tokens, &|tree| match tree {
        TokenTree::Punct(punct) => punct.as_char() == '&' || punct.as_char() == '\'',
        TokenTree::Ident(ident) => ident == "impl",
        _ => false,
    })
}

fn contains(tokens: TokenStream, found: &dyn Fn(&TokenTree) -> bool) -> bool {
    tokens.into_iter().any(|tree| match &tree {
        TokenTree::Group(group) => contains(group.stream(), found),
        other => found(other),
    })
}

/// `&'a str` becomes `&'_ str`, so the answer takes the argument with any lifetime.
fn unnamed_lifetimes(tokens: TokenStream) -> TokenStream {
    let mut result = Vec::new();
    let mut trees = tokens.into_iter().peekable();

    while let Some(tree) = trees.next() {
        match tree {
            TokenTree::Punct(punct) if punct.as_char() == '\'' => {
                let name = trees.next();
                let is_static = matches!(&name, Some(TokenTree::Ident(ident)) if ident == "static");

                result.push(TokenTree::Punct(punct));
                match (is_static, name) {
                    (true, Some(name)) => result.push(name),
                    (_, Some(name)) => {
                        result.push(TokenTree::Ident(Ident::new("_", name.span())));
                    }
                    (_, None) => {}
                }
            }
            TokenTree::Group(group) => {
                let mut inner =
                    proc_macro2::Group::new(group.delimiter(), unnamed_lifetimes(group.stream()));

                inner.set_span(group.span());
                result.push(TokenTree::Group(inner));
            }
            other => result.push(other),
        }
    }

    result.into_iter().collect()
}

/// Outside the `impl`, `Self` is another type, so it is written by name.
fn replace_self(tokens: TokenStream, self_ty: &Type) -> TokenStream {
    tokens
        .into_iter()
        .map(|tree| match tree {
            TokenTree::Ident(ident) if ident == "Self" => self_ty.to_token_stream(),
            TokenTree::Group(group) => {
                let mut inner = proc_macro2::Group::new(
                    group.delimiter(),
                    replace_self(group.stream(), self_ty),
                );

                inner.set_span(group.span());
                TokenTree::Group(inner).into_token_stream()
            }
            other => other.into_token_stream(),
        })
        .collect()
}
