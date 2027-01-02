use quote::quote;

use crate::model::expand;

/// The message of the error of `#[model]` over the struct.
fn error(args: proc_macro2::TokenStream, item: proc_macro2::TokenStream) -> String {
    match expand(args, item) {
        Ok(_) => String::from("it compiled"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_field_with_the_name_of_a_function_points_to_column() {
    let message = error(
        quote!(),
        quote!(
            struct Post {
                id: i64,
                query: String,
            }
        ),
    );

    assert_eq!(
        message,
        "a field of a model can't be named `query`, as `Post::query()`: name the field \
         otherwise and keep the column with `#[column(\"query\")]`"
    );

    assert!(
        expand(
            quote!(),
            quote!(
                struct Post {
                    id: i64,
                    #[column("query")]
                    search: String,
                }
            )
        )
        .is_ok()
    );
}

#[test]
fn a_model_needs_one_key() {
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct Page {
                    slug: String,
                }
            )
        ),
        "a model needs a key: a field `id`, or `#[key]` on another field"
    );
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct Page {
                    #[key]
                    slug: String,
                    #[key]
                    title: String,
                }
            )
        ),
        "a model has one key: keep `#[key]` on one field"
    );
    assert!(
        expand(
            quote!(),
            quote!(
                struct Page {
                    #[key]
                    slug: String,
                    title: String,
                }
            )
        )
        .is_ok()
    );
}

#[test]
fn a_model_is_a_struct_of_named_fields_without_generics() {
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct Row<T> {
                    id: T,
                }
            )
        ),
        "a model can't have generics: each model is the rows of one table"
    );
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct Row(i64);
            )
        ),
        "a model is a struct with named fields, one for each column"
    );
}

#[test]
fn the_options_are_the_table_and_the_connection() {
    assert!(
        error(
            quote!(schema = "x"),
            quote!(
                struct User {
                    id: i64,
                }
            )
        )
        .starts_with("`#[model]` takes")
    );
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct User {
                    id: i64,
                    #[column(read)]
                    name: String,
                }
            )
        ),
        "expected the name of the column, as `#[column(\"is_admin\")]`"
    );

    let expanded = expand(
        quote!(table = "people", connection = "archive"),
        quote!(
            struct User {
                id: i64,
            }
        ),
    )
    .unwrap()
    .to_string();

    assert!(expanded.contains("table : \"people\""));
    assert!(expanded.contains("connection : \"archive\""));
    assert!(expanded.contains("columns : & [\"people.id\"]"));
}

#[test]
fn the_derives_of_the_struct_are_kept_without_repeating_them() {
    let expanded = expand(
        quote!(),
        quote!(
            #[derive(Clone, serde::Serialize)]
            struct User {
                id: i64,
            }
        ),
    )
    .unwrap()
    .to_string();

    assert_eq!(expanded.matches("Clone").count(), 1);
    assert_eq!(expanded.matches("Serialize").count(), 1);
    assert!(expanded.contains(":: core :: fmt :: Debug"));
    assert!(!expanded.contains("serde (crate"));
}

#[test]
fn a_raw_name_is_the_column_without_its_prefix() {
    let expanded = expand(
        quote!(),
        quote!(
            struct Post {
                id: i64,
                r#type: String,
            }
        ),
    )
    .unwrap()
    .to_string();

    assert!(expanded.contains("\"posts.type\""));
    assert!(expanded.contains("ModelColumn :: new (\"type\")"));
    assert!(expanded.contains("const r#type"));
}

#[test]
fn each_column_is_one_field_with_a_name_of_postgresql() {
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct User {
                    id: i64,
                    #[column("name")]
                    nick: String,
                    name: String,
                }
            )
        ),
        "two fields of the model are the column `name`"
    );
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct User {
                    id: i64,
                    #[column("first name")]
                    name: String,
                }
            )
        ),
        "expected the name of the column, as `#[column(\"is_admin\")]`"
    );
    assert_eq!(
        error(
            quote!(),
            quote!(
                struct User {
                    id: i64,
                    #[cfg(feature = "x")]
                    name: String,
                }
            )
        ),
        "a column of a model can't have `#[cfg]`: the table has it in every build"
    );
    assert_eq!(
        error(
            quote!(table = "users; drop"),
            quote!(
                struct User {
                    id: i64,
                }
            )
        ),
        "the table is a name, or a schema and a name, as `people` or `archive.people`"
    );
    assert!(
        expand(
            quote!(table = "archive.people"),
            quote!(
                struct User {
                    id: i64,
                }
            )
        )
        .is_ok()
    );
}
