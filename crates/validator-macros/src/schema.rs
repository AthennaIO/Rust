//! The JSON Schema of a struct: the `schemars::JsonSchema` that both derives write.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Result};

use crate::krate;
use crate::model::{DefaultValue, Derive, Field, Shape, Struct};
use crate::rules::Rule;

pub(crate) fn derive(input: &DeriveInput) -> Result<TokenStream> {
    let model = Struct::parse(input, Derive::Schema)?;
    let v = krate::validator();

    Ok(implement(&model, &v, Derive::Schema))
}

/// The `impl schemars::JsonSchema` of the struct.
pub(crate) fn implement(model: &Struct, v: &TokenStream, derive: Derive) -> TokenStream {
    let ident = &model.ident;
    let schemars = quote!(#v::__private::schemars);
    let helpers = quote!(#v::__private::schema);
    let json = quote!(#v::__private::serde_json);
    let mut generics = model.generics.clone();

    for parameter in generics.type_params_mut() {
        parameter
            .bounds
            .push(syn::parse_quote!(#schemars::JsonSchema));
    }

    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    let parameters: Vec<_> = model
        .generics
        .type_params()
        .map(|parameter| &parameter.ident)
        .collect();
    let name = ident.to_string();
    let schema_name = if parameters.is_empty() {
        quote!(::std::borrow::Cow::Borrowed(#name))
    } else {
        quote! {
            ::std::borrow::Cow::Owned(
                [#name.to_string() #(, <#parameters as #schemars::JsonSchema>::schema_name().into_owned())*].join("_for_")
            )
        }
    };

    // A field that keeps the unknown keys lets them in, as a flattened map does.
    let keeps_unknown = model
        .fields
        .iter()
        .any(|field| field.unknown && !field.skip);
    let fields = model.fields.iter().filter(|field| !field.skip && !field.unknown).map(|field| {
        let ty = &field.ty;

        if field.flatten {
            return quote! {
                #helpers::flatten(
                    &mut __properties,
                    &mut __required,
                    &mut __additional,
                    <#ty as #schemars::JsonSchema>::json_schema(__generator),
                );
            };
        }

        let name = &field.name;
        let schema = field_schema(field, v, derive);
        let required = match derive {
            Derive::Validate => !field.may_be_missing(),
            Derive::Schema => !field.optional_output,
        };
        let description = field.docs.as_ref().map(|docs| quote!(#helpers::set(&mut __schema, "description", #docs);));
        let example = field.example.as_ref().map(|example| quote!(#helpers::example(&mut __schema, &#example);));
        let default = match (&field.default, derive) {
            (Some(default), Derive::Validate) => {
                let value = match default {
                    DefaultValue::Trait => quote!(::std::default::Default::default()),
                    DefaultValue::Value(syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(text), .. })) => {
                        quote!(::std::convert::From::from(#text))
                    }
                    DefaultValue::Value(value) => quote!(#value),
                    DefaultValue::Function(path) => quote!(#path()),
                };

                Some(quote! {{
                    let __default: #ty = #value;
                    use #helpers::{DefaultViaSerde as _, DefaultViaNone as _};
                    if let ::std::option::Option::Some(__default) = (&&#helpers::DefaultOf(&__default)).json() {
                        #helpers::set(&mut __schema, "default", __default);
                    }
                }})
            }
            _ => None,
        };

        // The field that `confirmed` compares, with the same schema. It is only required with a
        // field that is never missing nor `null`: a JSON Schema cannot say "when it is not `null`".
        let confirmation = field.confirmation().map(|other| {
            let always = required && matches!(field.shape, Shape::Leaf(_) | Shape::Vec(_) | Shape::Map(..) | Shape::Box(_));
            let text = if always {
                format!("The same value as `{name}`.")
            } else {
                format!("The same value as `{name}`, when `{name}` has a value.")
            };

            quote! {
                let mut __other = __properties.get(#name).cloned().unwrap_or_default();
                #helpers::set(&mut __other, "description", #text);
                __properties.entry(#other).or_insert(__other);
                if #always {
                    __required.push(::std::string::String::from(#other));
                }
            }
        });

        quote! {{
            let mut __schema: #json::Value = #schema;
            #description
            #default
            #example
            __properties.insert(::std::string::String::from(#name), __schema);
            if #required {
                __required.push(::std::string::String::from(#name));
            }
            #confirmation
        }}
    });

    let unknown = if model.deny_unknown {
        quote!(__object.insert("additionalProperties".into(), #json::Value::Bool(false));)
    } else {
        quote! {
            if let ::std::option::Option::Some(__additional) = __additional {
                __object.insert("additionalProperties".into(), __additional);
            }
        }
    };
    let description = model
        .docs
        .as_ref()
        .map(|docs| quote!(__object.insert("description".into(), #json::Value::from(#docs));));

    quote! {
        #[automatically_derived]
        impl #impl_generics #schemars::JsonSchema for #ident #type_generics #where_clause {
            fn schema_name() -> ::std::borrow::Cow<'static, str> {
                #schema_name
            }

            fn schema_id() -> ::std::borrow::Cow<'static, str> {
                ::std::borrow::Cow::Borrowed(::std::any::type_name::<Self>())
            }

            #[allow(unused_mut, unused_imports, clippy::all)]
            fn json_schema(__generator: &mut #schemars::SchemaGenerator) -> #schemars::Schema {
                use #helpers::{SchemaViaAny as _, SchemaViaEnum as _, SchemaViaJson as _};

                let mut __properties = #json::Map::new();
                let mut __required: ::std::vec::Vec<::std::string::String> = ::std::vec::Vec::new();
                let mut __additional: ::std::option::Option<#json::Value> =
                    #keeps_unknown.then_some(#json::Value::Bool(true));

                #(#fields)*

                let mut __object = #json::Map::new();
                __object.insert("type".into(), #json::Value::from("object"));
                #description
                __object.insert("properties".into(), #json::Value::Object(__properties));
                if !__required.is_empty() {
                    let mut __seen = ::std::collections::HashSet::new();
                    __required.retain(|__name| __seen.insert(__name.clone()));
                    __object.insert("required".into(), #json::Value::from(__required));
                }
                #unknown

                #schemars::Schema::from(__object)
            }
        }
    }
}

/// The code of the schema of one field, with its rules.
fn field_schema(field: &Field, v: &TokenStream, derive: Derive) -> TokenStream {
    let helpers = quote!(#v::__private::schema);
    let schema = shape_schema(&field.shape, &field.rules, v);

    match (&field.shape, derive) {
        // `null` is accepted as missing, so the schema of the input accepts it too.
        (Shape::Sometimes(inner), Derive::Validate) if !matches!(**inner, Shape::Option(_)) => {
            quote!({ let mut __schema = #schema; #helpers::nullable(&mut __schema); __schema })
        }
        _ => schema,
    }
}

fn shape_schema(shape: &Shape, rules: &[Rule], v: &TokenStream) -> TokenStream {
    let helpers = quote!(#v::__private::schema);
    let json = quote!(#v::__private::serde_json);
    let each: Vec<Rule> = rules
        .iter()
        .filter_map(|rule| match rule {
            Rule::Each(each) => Some(each.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let own: Vec<TokenStream> = rules.iter().map(|rule| rule.schema_code(v)).collect();

    match shape {
        Shape::Option(inner) => {
            let inner = shape_schema(inner, rules, v);

            quote!({ let mut __schema = #inner; #helpers::nullable(&mut __schema); __schema })
        }
        Shape::Sometimes(inner) | Shape::Box(inner) => shape_schema(inner, rules, v),
        Shape::Leaf(ty) => quote!({
            let mut __schema: #json::Value =
                (&&&#helpers::SchemaLeaf::<#ty>::new()).schema(__generator).to_value();
            #(#own)*
            __schema
        }),
        Shape::Vec(inner) => {
            let items = shape_schema(inner, &each, v);

            quote!({
                let __items = #items;
                let mut __schema = #json::json!({ "type": "array", "items": __items });
                #(#own)*
                __schema
            })
        }
        Shape::Map(_, inner) => {
            let items = shape_schema(inner, &each, v);

            quote!({
                let __items = #items;
                let mut __schema = #json::json!({ "type": "object", "additionalProperties": __items });
                #(#own)*
                __schema
            })
        }
    }
}
