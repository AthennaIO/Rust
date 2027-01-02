//! What `#[model]` writes: the derives, the `Model` impl, a typed constant for each column
//! and the functions of the model, as `User::find(7)`.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::{Attribute, ItemStruct, Path};

use crate::krate;
use crate::parse::{Model, Options};

pub(crate) fn expand(args: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let mut item: ItemStruct = syn::parse2(item)?;
    let model = Model::parse(Options::parse(args)?, &mut item)?;
    let db = krate::database();

    add_derives(&mut item, &db)?;

    let model_impl = model_impl(&model, &db);
    let columns = column_constants(&model, &db);
    let functions = functions(&model, &item, &db);

    Ok(quote! {
        #item
        #model_impl
        #columns
        #functions
    })
}

/// `Clone`, `Debug` and `Serialize`, unless the struct derives them already.
fn add_derives(item: &mut ItemStruct, db: &TokenStream) -> syn::Result<()> {
    let mut derived = Vec::new();

    for attribute in item
        .attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("derive"))
    {
        attribute.parse_nested_meta(|meta| {
            if let Some(last) = meta.path.segments.last() {
                derived.push(last.ident.to_string());
            }

            Ok(())
        })?;
    }

    let has = |name: &str| derived.iter().any(|derive| derive == name);
    let mut derives: Vec<TokenStream> = Vec::new();

    if !has("Clone") {
        derives.push(quote!(::core::clone::Clone));
    }

    if !has("Debug") {
        derives.push(quote!(::core::fmt::Debug));
    }

    if !has("Serialize") {
        let serde = quote!(#db::__private::serde).to_string();

        derives.push(quote!(#db::__private::serde::Serialize));
        item.attrs.push(syn::parse_quote!(#[serde(crate = #serde)]));
    }

    if !derives.is_empty() {
        item.attrs
            .insert(0, syn::parse_quote!(#[derive(#(#derives),*)]));
    }

    Ok(())
}

fn model_impl(model: &Model, db: &TokenStream) -> TokenStream {
    let ident = &model.ident;
    let name = ident.unraw().to_string();
    let table = &model.table;
    let connection = &model.connection;
    let key = &model.columns[model.key];
    let (key_name, key_ty) = (&key.name, &key.ty);
    let qualified = model
        .columns
        .iter()
        .map(|column| format!("{table}.{}", column.name));
    let reads = model.columns.iter().map(|column| {
        let (field, name) = (&column.field, &column.name);

        quote!(#field: #db::__private::column(&mut record, #name)?)
    });

    quote! {
        impl #db::model::Model for #ident {
            type Key = #key_ty;

            const META: #db::model::Meta = #db::model::Meta {
                name: #name,
                table: #table,
                connection: #connection,
                key: #key_name,
                columns: &[#(#qualified),*],
            };

            fn from_record(
                mut record: #db::Record,
            ) -> ::core::result::Result<Self, #db::DatabaseError> {
                ::core::result::Result::Ok(Self { #(#reads),* })
            }
        }
    }
}

fn column_constants(model: &Model, db: &TokenStream) -> TokenStream {
    let ident = &model.ident;
    let constants = model.columns.iter().map(|column| {
        let (field, name, ty, vis) = (&column.field, &column.name, &column.ty, &column.vis);
        let docs: Vec<Attribute> = if column.docs.is_empty() {
            let text = format!(" The column `{name}` of `{}`.", model.table);

            vec![syn::parse_quote!(#[doc = #text])]
        } else {
            column.docs.clone()
        };

        quote! {
            #(#docs)*
            #[allow(non_upper_case_globals)]
            #vis const #field: #db::model::ModelColumn<#ident, #ty> =
                #db::model::ModelColumn::new(#name);
        }
    });

    // A model of a binary may leave columns and functions unused, as any type of a crate.
    quote! {
        #[allow(dead_code)]
        impl #ident {
            #(#constants)*
        }
    }
}

/// The functions of the model, each a short call of its query.
fn functions(model: &Model, item: &ItemStruct, db: &TokenStream) -> TokenStream {
    let ident = &model.ident;
    let vis = &item.vis;
    let table = &model.table;
    let query = quote!(#db::model::ModelQueryBuilder<#ident>);
    let error = quote!(#db::DatabaseError);
    let lookup: Path = syn::parse_quote!(#db::model::Lookup<#ident>);
    let many: Path = syn::parse_quote!(#db::model::LookupMany<#ident>);
    let column = quote!(#db::model::ModelColumn<#ident, T>);
    let future = |output: TokenStream| quote!(impl ::core::future::Future<Output = ::core::result::Result<#output, #error>> + ::core::marker::Send);
    let (one, maybe, list, flag) = (
        future(quote!(Self)),
        future(quote!(::core::option::Option<Self>)),
        future(quote!(::std::vec::Vec<Self>)),
        future(quote!(bool)),
    );
    let (plucked, plucked_many) = (
        future(quote!(::core::option::Option<T>)),
        future(quote!(::std::vec::Vec<T>)),
    );
    let docs = |text: String| -> Attribute {
        let text = format!(" {text}");

        syn::parse_quote!(#[doc = #text])
    };
    let query_doc = docs(format!(
        "A query of the rows of `{table}`, whose reads return `{ident}`."
    ));
    let find_doc = docs(format!(
        "The `{ident}` of the key, or the first that matches the condition, or `None`."
    ));
    let fail_doc = docs(format!(
        "As `find()`, or the 404 `E_NOT_FOUND_DATA_ERROR` that names `{ident}`."
    ));
    let or_doc = docs(format!(
        "As `find()`, or what the function returns when no `{ident}` matches."
    ));
    let many_doc = docs(format!(
        "The `{ident}` of each key, or every one that matches the condition."
    ));
    let exists_doc = docs(format!(
        "Whether a `{ident}` has the key, or matches the condition."
    ));
    let pluck_doc = docs(format!(
        "One column of the `{ident}` of the key, or of the first that matches."
    ));
    let pluck_many_doc = docs(format!(
        "One column of each `{ident}` that matches the condition."
    ));
    let condition = format_ident!("into_condition");

    quote! {
        #[allow(dead_code)]
        impl #ident {
            #query_doc
            #[track_caller]
            #vis fn query() -> #query {
                #db::model::ModelQueryBuilder::new()
            }

            #find_doc
            #[track_caller]
            #vis fn find(key: impl #lookup) -> #maybe {
                Self::query().filter(<_ as #lookup>::#condition(key)).find()
            }

            #fail_doc
            #[track_caller]
            #vis fn find_or_fail(key: impl #lookup) -> #one {
                Self::query().filter(<_ as #lookup>::#condition(key)).find_or_fail()
            }

            #or_doc
            #[track_caller]
            #vis fn find_or<F, Fut>(key: impl #lookup, otherwise: F) -> #one
            where
                F: ::core::ops::FnOnce() -> Fut + ::core::marker::Send,
                Fut: ::core::future::Future<Output = ::core::result::Result<Self, #error>> + ::core::marker::Send,
            {
                Self::query().filter(<_ as #lookup>::#condition(key)).find_or(otherwise)
            }

            #many_doc
            #[track_caller]
            #vis fn find_many(keys: impl #many) -> #list {
                Self::query().filter(<_ as #many>::#condition(keys)).find_many()
            }

            #exists_doc
            #[track_caller]
            #vis fn exists(key: impl #lookup) -> #flag {
                Self::query().filter(<_ as #lookup>::#condition(key)).exists()
            }

            #pluck_doc
            #[track_caller]
            #vis fn pluck<T>(column: #column, key: impl #lookup) -> #plucked
            where
                T: #db::__private::serde::de::DeserializeOwned + ::core::marker::Send,
            {
                Self::query().filter(<_ as #lookup>::#condition(key)).pluck(column)
            }

            #pluck_many_doc
            #[track_caller]
            #vis fn pluck_many<T>(column: #column, keys: impl #many) -> #plucked_many
            where
                T: #db::__private::serde::de::DeserializeOwned + ::core::marker::Send,
            {
                Self::query().filter(<_ as #many>::#condition(keys)).pluck_many(column)
            }
        }
    }
}
