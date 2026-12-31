//! The code of `#[derive(Validate)]`: read a JSON value field by field.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{DeriveInput, Result};

use crate::krate;
use crate::model::{DefaultValue, Derive, Field, Shape, Struct};
use crate::rules::{Rule, presence_code};
use crate::schema;

pub(crate) fn derive(input: &DeriveInput) -> Result<TokenStream> {
    let model = Struct::parse(input, Derive::Validate)?;
    let v = krate::validator();
    let ident = &model.ident;

    let mut reads = Vec::new();
    let mut builds = Vec::new();
    let mut names = Vec::new();
    let mut flattened = Vec::new();
    let mut rest = None;
    let mut writes = Vec::new();

    for (index, field) in model.fields.iter().enumerate() {
        let var = format_ident!("__field_{index}");
        let member = &field.ident;
        let ty = &field.ty;

        builds.push(quote!(#member: #var?));

        if field.unknown {
            rest = Some((var, ty.clone()));
            writes.push(quote! {
                let mut __known: ::std::vec::Vec<&'static str> = ::std::vec::Vec::new();
                <Self as #v::Validate>::__fields(&mut __known);

                for (__key, __item) in __object {
                    if !__known.contains(&__key.as_str()) {
                        __out.insert(__key.clone(), __item.clone());
                    }
                }
            });
            continue;
        }

        if field.flatten {
            writes.push(quote! {
                if let #v::__private::Value::Object(__inner) =
                    <#ty as #v::Validate>::__to_value(&self.#member, __raw)
                {
                    __out.extend(__inner);
                }
            });
            flattened.push(ty.clone());
            reads.push(quote! {
                __cx.flatten_next();
                let #var: ::std::option::Option<#ty> =
                    <#ty as #v::Validate>::__validate_at(__input, __cx).await;
            });
            continue;
        }

        if field.skip {
            reads.push(quote! {
                let #var: ::std::option::Option<#ty> = ::std::option::Option::Some(::std::default::Default::default());
            });
            continue;
        }

        names.push(field.name.clone());
        names.extend(field.confirmation());
        reads.push(read_field(field, &var, &v));
        writes.push(write_field(field, &v));
    }

    let check_unknown = model.deny_unknown || rest.is_some();
    let unknown = if check_unknown {
        let deny = model.deny_unknown.then(|| {
            quote! {
                if !__flattened {
                for __key in __object.keys() {
                    if !__known.contains(&__key.as_str()) {
                        __cx.push_key(__key);
                        __cx.report("unknown", ::std::option::Option::None);
                        __cx.pop();
                    }
                }
                }
            }
        });
        let keep = rest.map(|(var, ty)| {
            quote! {
                let #var: ::std::option::Option<#ty> = ::std::option::Option::Some(
                    __object
                        .iter()
                        .filter(|(__key, _)| !__known.contains(&__key.as_str()))
                        .map(|(__key, __value)| (__key.clone(), __value.clone()))
                        .collect(),
                );
            }
        });

        quote! {
            let mut __known: ::std::vec::Vec<&'static str> = ::std::vec::Vec::new();
            <Self as #v::Validate>::__fields(&mut __known);
            #deny
            #keep
        }
    } else {
        quote!()
    };

    let struct_rules = model.rules.iter().map(|rule| {
        quote! {
            if !__cx.failed() {
                let __rule = #rule;
                let mut __field = #v::__private::Field::of_struct(__cx);
                let __result = #v::ValidationRule::validate(&__rule, &__value, &mut __field).await;
                __field.finish(__cx);
                if let ::std::result::Result::Err(__error) = __result {
                    __cx.fail(__error);
                }
            }
        }
    });

    let schema = schema::implement(&model, &v, Derive::Validate);

    Ok(quote! {
        #[automatically_derived]
        impl #v::Validate for #ident {
            #[allow(unused_mut, unused_variables, unused_imports, clippy::all)]
            fn __validate_at<'__a>(
                __input: &'__a #v::__private::Value,
                __cx: &'__a mut #v::__private::Context,
            ) -> impl ::std::future::Future<Output = ::std::option::Option<Self>> + ::std::marker::Send + '__a {
                async move {
                    use #v::__private::dispatch::{ViaEnum as _, ViaInput as _, ViaSerde as _, ViaValidate as _};

                    let __flattened = __cx.take_flatten();

                    let ::std::option::Option::Some(__object) = __input.as_object() else {
                        __cx.report("object", ::std::option::Option::None);
                        return ::std::option::Option::None;
                    };

                    #(#reads)*
                    #unknown

                    let mut __value = Self { #(#builds),* };
                    let __mark = __cx.errors_len();
                    #(#struct_rules)*

                    (__cx.errors_len() == __mark).then_some(__value)
                }
            }

            fn __fields(__fields: &mut ::std::vec::Vec<&'static str>) {
                #(__fields.push(#names);)*
                #(<#flattened as #v::Validate>::__fields(__fields);)*
            }

            #[allow(unused_mut, unused_variables, unused_imports, clippy::all)]
            fn __to_value(&self, __raw: &#v::__private::Value) -> #v::__private::Value {
                use #v::__private::dispatch::{ViaEnum as _, ViaInput as _, ViaSerde as _, ViaValidate as _};

                let __empty = #v::__private::serde_json::Map::new();
                let __object = __raw.as_object().unwrap_or(&__empty);
                let mut __out = #v::__private::serde_json::Map::new();

                #(#writes)*

                #v::__private::Value::Object(__out)
            }
        }

        #schema
    })
}

/// The code that reads one field of `__object` into `var`, an `Option` of its type.
fn read_field(field: &Field, var: &syn::Ident, v: &TokenStream) -> TokenStream {
    let name = &field.name;
    let ty = &field.ty;
    let value = quote!(#v::__private::Value);
    let required = quote!({
        __cx.report("required", ::std::option::Option::None);
        ::std::option::Option::None
    });

    let parse = field.parse.as_ref().map(|function| {
        quote! {
            let __parsed: ::std::option::Option<#value> = __entry.map(|__raw| (#function)(__raw.clone()));
            let __entry = __parsed.as_ref();
        }
    });

    let (missing, null, present) = match &field.shape {
        Shape::Option(inner) => {
            let read = read_shape(inner, &field.rules, field, v);
            let presence = presence_code(&field.rules, v);
            let absent = quote!(if #presence { #required } else { ::std::option::Option::Some(::std::option::Option::None) });
            let missing = if field.nullable {
                required.clone()
            } else {
                absent.clone()
            };

            (
                missing,
                absent,
                quote!(#read.map(::std::option::Option::Some)),
            )
        }
        Shape::Sometimes(inner) => {
            let sometimes = quote!(#v::Sometimes);
            let missing = quote!(::std::option::Option::Some(#sometimes::Missing));

            match &**inner {
                Shape::Option(nullable) => {
                    let read = read_shape(nullable, &field.rules, field, v);

                    (
                        missing,
                        quote!(::std::option::Option::Some(#sometimes::Present(::std::option::Option::None))),
                        quote!(#read.map(|__value| #sometimes::Present(::std::option::Option::Some(__value)))),
                    )
                }
                other => {
                    let read = read_shape(other, &field.rules, field, v);

                    (
                        missing.clone(),
                        missing,
                        quote!(#read.map(#sometimes::Present)),
                    )
                }
            }
        }
        shape => {
            let read = read_shape(shape, &field.rules, field, v);
            let fallback = match &field.default {
                Some(default) => {
                    let value = default_value(default);
                    quote!(::std::option::Option::Some(#value))
                }
                None => required.clone(),
            };

            // A default fills a field that is missing. `null` is not missing.
            (fallback, required, read)
        }
    };

    quote! {
        let #var: ::std::option::Option<#ty> = {
            __cx.push_field(#name);
            let __entry: ::std::option::Option<&#value> = __object.get(#name);
            #parse
            let __got: ::std::option::Option<#ty> = match __entry {
                ::std::option::Option::None => #missing,
                ::std::option::Option::Some(#value::Null) => #null,
                ::std::option::Option::Some(__raw) => #present,
            };
            __cx.pop();
            __got
        };
    }
}

/// The code that writes one field of `self` into `__out`, the JSON of the value that was
/// read. A field that did not come, and has no default, stays out, as `null` stays `null`.
fn write_field(field: &Field, v: &TokenStream) -> TokenStream {
    let name = &field.name;
    let member = &field.ident;
    let value = quote!(#v::__private::Value);
    let parse = field.parse.as_ref().map(|function| {
        quote! {
            let __parsed: ::std::option::Option<#value> = __entry.map(|__item| (#function)(__item.clone()));
            let __entry = __parsed.as_ref();
        }
    });
    let write = match &field.shape {
        Shape::Option(inner) => {
            let item = write_shape(inner, &quote!(__item), &quote!(__entry), &field.rules, v, 0);

            quote! {
                match &self.#member {
                    ::std::option::Option::Some(__item) => {
                        __out.insert(#name.into(), #item);
                    }
                    ::std::option::Option::None if __entry.is_some() => {
                        __out.insert(#name.into(), #value::Null);
                    }
                    ::std::option::Option::None => {}
                }
            }
        }
        Shape::Sometimes(inner) => {
            let item = write_shape(inner, &quote!(__item), &quote!(__entry), &field.rules, v, 0);

            quote! {
                if let #v::Sometimes::Present(__item) = &self.#member {
                    __out.insert(#name.into(), #item);
                }
            }
        }
        shape => {
            let item = write_shape(
                shape,
                &quote!((&self.#member)),
                &quote!(__entry),
                &field.rules,
                v,
                0,
            );

            quote!(__out.insert(#name.into(), #item);)
        }
    };

    quote! {{
        let __entry: ::std::option::Option<&#value> = __object.get(#name);
        #parse
        #write
    }}
}

/// The JSON of `item`, a reference to a value of the shape, read from `raw`, an `Option`
/// of the JSON it came from.
fn write_shape(
    shape: &Shape,
    item: &TokenStream,
    raw: &TokenStream,
    rules: &[Rule],
    v: &TokenStream,
    depth: usize,
) -> TokenStream {
    let value = quote!(#v::__private::Value);
    let each = format_ident!("__item_{depth}");
    let from = format_ident!("__raw_{depth}");
    // The rules of the items of a list or a map, as `read_shape` takes them.
    let items: Vec<Rule> = rules
        .iter()
        .filter_map(|rule| match rule {
            Rule::Each(each) => Some(each.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let inner = |shape: &Shape, rules: &[Rule]| {
        write_shape(shape, &quote!(#each), &quote!(#from), rules, v, depth + 1)
    };

    match shape {
        Shape::Option(shape) => {
            let write = inner(shape, rules);

            quote! {
                match #item {
                    ::std::option::Option::Some(#each) => {
                        let #from = #raw;
                        #write
                    }
                    ::std::option::Option::None => #value::Null,
                }
            }
        }
        Shape::Sometimes(shape) => {
            let write = inner(shape, rules);

            quote! {
                match #item {
                    #v::Sometimes::Present(#each) => {
                        let #from = #raw;
                        #write
                    }
                    #v::Sometimes::Missing => #value::Null,
                }
            }
        }
        Shape::Box(shape) => {
            let write = inner(shape, rules);

            quote! {{
                let #each = &**#item;
                let #from = #raw;
                #write
            }}
        }
        Shape::Leaf(ty) => {
            quote!((&&&&#v::__private::Leaf::<#ty>::new()).write(#item, #raw))
        }
        Shape::Vec(shape) => {
            let write = inner(shape, &items);
            let compact = rules.iter().any(|rule| matches!(rule, Rule::Compact));
            let filter = if compact {
                quote!(.filter(|__got| !#v::__private::rules::is_blank(__got)))
            } else {
                quote!()
            };

            quote! {{
                let __all: ::std::vec::Vec<&#value> = #raw
                    .and_then(#value::as_array)
                    .map(|__all| __all.iter() #filter .collect())
                    .unwrap_or_default();

                #value::Array(
                    #item
                        .iter()
                        .enumerate()
                        .map(|(__index, #each)| {
                            let #from = __all.get(__index).copied();
                            #write
                        })
                        .collect(),
                )
            }}
        }
        Shape::Map(_, shape) => {
            let write = inner(shape, &items);

            quote! {
                #value::Object(
                    #item
                        .iter()
                        .map(|(__key, #each)| {
                            let #from = #raw
                                .and_then(#value::as_object)
                                .and_then(|__all| __all.get(__key.as_str()));

                            (__key.to_string(), #write)
                        })
                        .collect(),
                )
            }
        }
    }
}

fn default_value(default: &DefaultValue) -> TokenStream {
    match default {
        DefaultValue::Trait => quote!(::std::default::Default::default()),
        DefaultValue::Value(syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        })) => {
            quote!(::std::convert::From::from(#text))
        }
        DefaultValue::Value(value) => quote!(#value),
        DefaultValue::Function(path) => quote!(#path()),
    }
}

/// The code that reads `__raw` as the shape, with the rules, into an `Option`.
fn read_shape(shape: &Shape, rules: &[Rule], field: &Field, v: &TokenStream) -> TokenStream {
    let bail = field.bail;
    let value = quote!(#v::__private::Value);
    let skip = quote!(#bail && __cx.errors_len() > __mark);
    let each: Vec<Rule> = rules
        .iter()
        .filter_map(|rule| match rule {
            Rule::Each(each) => Some(each.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let checks: Vec<TokenStream> = rules
        .iter()
        .filter(|rule| !rule.is_presence() && !matches!(rule, Rule::Each(_)))
        .map(|rule| {
            let code = rule.check_code(v, &field.name, is_kind(shape, NUMBERS));
            quote!(if !(#skip) { #code })
        })
        .collect();

    match shape {
        Shape::Option(inner) => {
            let read = read_shape(inner, rules, field, v);

            quote!(if __raw.is_null() {
                ::std::option::Option::Some(::std::option::Option::None)
            } else {
                #read.map(::std::option::Option::Some)
            })
        }
        Shape::Sometimes(inner) => {
            let read = read_shape(inner, rules, field, v);

            quote!(#read.map(#v::Sometimes::Present))
        }
        Shape::Box(inner) => {
            let read = read_shape(inner, rules, field, v);

            quote!(#read.map(::std::boxed::Box::new))
        }
        Shape::Leaf(ty) => {
            // A `bool` with `accepted` takes its texts, as `"yes"`, which are not a `bool`.
            let accepted = rules.iter().any(|rule| matches!(rule, Rule::Accepted));
            let read = if accepted && is_kind(shape, &["bool"]) {
                quote!(#v::__private::rules::read_accepted(__raw, __cx))
            } else {
                quote!((&&&&#v::__private::Leaf::<#ty>::new()).read(__raw, __cx).await)
            };

            read_leaf(read, &checks)
        }
        Shape::Vec(inner) => {
            let read = read_shape(inner, &each, field, v);
            let compact = rules.iter().any(|rule| matches!(rule, Rule::Compact));
            let filter = if compact {
                quote!(.filter(|__item| !#v::__private::rules::is_blank(__item)))
            } else {
                quote!()
            };
            let sizes = size_checks(rules, v, field, &skip);
            let distinct = rules.iter().find_map(|rule| match rule {
                Rule::Distinct(by) => {
                    let by = by.as_ref().map_or_else(|| quote!(::std::option::Option::None), |by| quote!(::std::option::Option::Some(#by)));
                    Some(quote!(if !(#skip) { #v::__private::rules::distinct(&__items, #by, __cx); }))
                }
                _ => None,
            });
            let typed = typed_checks(rules, v, field, &skip);
            // One file of a form, sent without `[]`, is a list of one.
            let alone = match &**inner {
                Shape::Leaf(ty) => quote! {
                    let __one;
                    let __raw = match __raw {
                        #value::Object(_) if (&&&&#v::__private::Leaf::<#ty>::new()).alone(__raw) => {
                            __one = #value::Array(::std::vec![__raw.clone()]);
                            &__one
                        }
                        _ => __raw,
                    };
                },
                _ => quote!(),
            };

            quote! {{
                let __mark = __cx.errors_len();
                #alone

                match __raw {
                    #value::Array(__all) => {
                        let __items: ::std::vec::Vec<&#value> = __all.iter() #filter .collect();
                        {
                            let __value = #v::__private::rules::Size::list(__items.len());
                            #(#sizes)*
                        }
                        #distinct

                        if #skip {
                            ::std::option::Option::None
                        } else {
                            let mut __out = ::std::vec::Vec::with_capacity(__items.len());
                            let mut __ok = true;

                            for (__index, __item) in __items.into_iter().enumerate() {
                                __cx.push_index(__index);
                                let __raw: &#value = __item;
                                let __got = #read;
                                __cx.pop();

                                match __got {
                                    ::std::option::Option::Some(__got) => __out.push(__got),
                                    ::std::option::Option::None => __ok = false,
                                }
                            }

                            if __ok {
                                let mut __value = __out;
                                #(#typed)*

                                (__cx.errors_len() == __mark).then_some(__value)
                            } else {
                                ::std::option::Option::None
                            }
                        }
                    }
                    _ => {
                        __cx.report("array", ::std::option::Option::None);
                        ::std::option::Option::None
                    }
                }
            }}
        }
        Shape::Map(map, inner) => {
            let read = read_shape(inner, &each, field, v);
            let sizes = size_checks(rules, v, field, &skip);
            let typed = typed_checks(rules, v, field, &skip);

            quote! {{
                let __mark = __cx.errors_len();

                match __raw {
                    #value::Object(__entries) => {
                        {
                            let __value = #v::__private::rules::Size::record(__entries.len());
                            #(#sizes)*
                        }

                        if #skip {
                            ::std::option::Option::None
                        } else {
                            let mut __out = ::std::vec::Vec::with_capacity(__entries.len());
                            let mut __ok = true;

                            for (__key, __item) in __entries {
                                __cx.push_key(__key);
                                let __raw: &#value = __item;
                                let __got = #read;
                                __cx.pop();

                                match __got {
                                    ::std::option::Option::Some(__got) => __out.push((__key.clone(), __got)),
                                    ::std::option::Option::None => __ok = false,
                                }
                            }

                            if __ok {
                                let mut __value: #map = __out.into_iter().collect();
                                #(#typed)*

                                (__cx.errors_len() == __mark).then_some(__value)
                            } else {
                                ::std::option::Option::None
                            }
                        }
                    }
                    _ => {
                        __cx.report("record", ::std::option::Option::None);
                        ::std::option::Option::None
                    }
                }
            }}
        }
    }
}

/// The rules of size of a list or a map, which run on `__value`, its `Size`.
fn size_checks(
    rules: &[Rule],
    v: &TokenStream,
    field: &Field,
    skip: &TokenStream,
) -> Vec<TokenStream> {
    rules
        .iter()
        .filter(|rule| {
            matches!(
                rule,
                Rule::MinLength(_) | Rule::MaxLength(_) | Rule::FixedLength(_) | Rule::NotEmpty
            )
        })
        .map(|rule| {
            let code = match rule {
                Rule::NotEmpty => quote!(#v::__private::rules::not_empty(&__value, __cx);),
                rule => rule.check_code(v, &field.name, false),
            };

            quote!(if !(#skip) { #code })
        })
        .collect()
}

/// The rules of the project and of files on a whole list or map, which run once its
/// items are read.
fn typed_checks(
    rules: &[Rule],
    v: &TokenStream,
    field: &Field,
    skip: &TokenStream,
) -> Vec<TokenStream> {
    rules
        .iter()
        .filter(|rule| matches!(rule, Rule::Use(_)) || rule.is_file())
        .map(|rule| {
            let code = rule.check_code(v, &field.name, false);

            quote!(if !(#skip) { #code })
        })
        .collect()
}

/// The numbers of Rust, whose rule `in` has a message of its own.
const NUMBERS: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64",
];

/// The leaf is one of these types, written by its name.
fn is_kind(shape: &Shape, kinds: &[&str]) -> bool {
    let Shape::Leaf(syn::Type::Path(path)) = shape else {
        return false;
    };

    path.path
        .get_ident()
        .is_some_and(|ident| kinds.contains(&ident.to_string().as_str()))
}

/// Read a leaf with `read`, an `Option` of its type, then run its rules.
fn read_leaf(read: TokenStream, checks: &[TokenStream]) -> TokenStream {
    quote! {{
        let __mark = __cx.errors_len();

        match #read {
            ::std::option::Option::None => ::std::option::Option::None,
            ::std::option::Option::Some(mut __value) => {
                #(#checks)*

                (__cx.errors_len() == __mark).then_some(__value)
            }
        }
    }}
}
