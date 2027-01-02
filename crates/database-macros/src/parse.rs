//! What `#[model]` reads: its options, and each field with its column.

use heck::ToSnakeCase;
use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{Attribute, Fields, Ident, ItemStruct, LitStr, Type, Visibility};

/// The names of the functions that `#[model]` writes, and of the methods that the next parts
/// write: a column constant of the same name would not compile.
const TAKEN: &[&str] = &[
    "query",
    "find",
    "find_or_fail",
    "find_or",
    "find_many",
    "exists",
    "pluck",
    "pluck_many",
    "create",
    "create_many",
    "create_or_update",
    "create_or_ignore",
    "create_or_first",
    "find_or_create",
    "upsert",
    "update",
    "delete",
    "destroy",
    "truncate",
    "increment",
    "decrement",
    "refresh",
    "fresh",
    "restore",
    "force_delete",
    "is_trashed",
    "with_trashed",
    "only_trashed",
    "without_hooks",
];

/// The options of `#[model(..)]`.
#[derive(Default)]
pub(crate) struct Options {
    pub(crate) table: Option<String>,
    pub(crate) connection: Option<String>,
}

impl Options {
    pub(crate) fn parse(args: proc_macro2::TokenStream) -> syn::Result<Self> {
        let mut options = Self::default();
        let parser = syn::meta::parser(|meta| {
            if meta.path.is_ident("table") {
                let table = meta.value()?.parse::<LitStr>()?;
                let parts: Vec<String> = table.value().split('.').map(String::from).collect();

                if parts.len() > 2 || !parts.iter().all(|part| is_identifier(part)) {
                    return Err(syn::Error::new(
                        table.span(),
                        "the table is a name, or a schema and a name, as `people` or `archive.people`",
                    ));
                }

                options.table = Some(table.value());
                Ok(())
            } else if meta.path.is_ident("connection") {
                options.connection = Some(meta.value()?.parse::<LitStr>()?.value());
                Ok(())
            } else {
                Err(meta.error(
                    "`#[model]` takes `table = \"..\"` and `connection = \"..\"`, as \
                     `#[model(table = \"people\")]`",
                ))
            }
        });

        syn::parse::Parser::parse2(parser, args)?;
        Ok(options)
    }
}

/// A field of the model and its column.
pub(crate) struct Column {
    pub(crate) field: Ident,
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) vis: Visibility,
    pub(crate) docs: Vec<Attribute>,
    pub(crate) key: bool,
}

/// The model: its name, its table and its columns.
pub(crate) struct Model {
    pub(crate) ident: Ident,
    pub(crate) table: String,
    pub(crate) connection: String,
    pub(crate) columns: Vec<Column>,
    pub(crate) key: usize,
}

impl Model {
    /// Read the struct and take the attributes of `#[model]` out of its fields.
    pub(crate) fn parse(options: Options, item: &mut ItemStruct) -> syn::Result<Self> {
        if !item.generics.params.is_empty() {
            return Err(syn::Error::new(
                item.generics.span(),
                "a model can't have generics: each model is the rows of one table",
            ));
        }

        let Fields::Named(fields) = &mut item.fields else {
            return Err(syn::Error::new(
                item.ident.span(),
                "a model is a struct with named fields, one for each column",
            ));
        };

        let ident = item.ident.clone();
        let columns = fields
            .named
            .iter_mut()
            .map(|field| column(&ident, field))
            .collect::<syn::Result<Vec<_>>>()?;

        for (at, column) in columns.iter().enumerate() {
            if columns[..at].iter().any(|other| other.name == column.name) {
                return Err(syn::Error::new(
                    column.field.span(),
                    format!("two fields of the model are the column `{}`", column.name),
                ));
            }
        }

        let key = find_key(&ident, &columns)?;
        let table = options.table.unwrap_or_else(|| {
            pluralizer::pluralize(&ident.unraw().to_string().to_snake_case(), 2, false)
        });

        Ok(Self {
            ident,
            table,
            connection: options.connection.unwrap_or_else(|| "default".into()),
            columns,
            key,
        })
    }
}

/// The column of a field, without the attributes of `#[model]`, which only it reads.
fn column(model: &Ident, field: &mut syn::Field) -> syn::Result<Column> {
    let Some(ident) = field.ident.clone() else {
        return Err(syn::Error::new(
            field.span(),
            "a field of a model needs a name",
        ));
    };
    let field_name = ident.unraw().to_string();
    let mut name = field_name.clone();
    let mut key = false;
    let mut kept = Vec::new();

    for attribute in field.attrs.drain(..) {
        if attribute.path().is_ident("cfg") {
            return Err(syn::Error::new(
                attribute.span(),
                "a column of a model can't have `#[cfg]`: the table has it in every build",
            ));
        } else if attribute.path().is_ident("key") {
            attribute.meta.require_path_only()?;
            key = true;
        } else if attribute.path().is_ident("column") {
            name = attribute
                .parse_args::<LitStr>()
                .ok()
                .map(|name| name.value())
                .filter(|name| is_identifier(name))
                .ok_or_else(|| {
                    syn::Error::new(
                        attribute.span(),
                        "expected the name of the column, as `#[column(\"is_admin\")]`",
                    )
                })?;
        } else {
            kept.push(attribute);
        }
    }

    field.attrs = kept;

    if TAKEN.contains(&field_name.as_str()) {
        return Err(syn::Error::new(
            ident.span(),
            format!(
                "a field of a model can't be named `{field_name}`, as `{model}::{field_name}()`: \
                 name the field otherwise and keep the column with `#[column(\"{field_name}\")]`"
            ),
        ));
    }

    Ok(Column {
        docs: field
            .attrs
            .iter()
            .filter(|attribute| attribute.path().is_ident("doc"))
            .cloned()
            .collect(),
        field: ident,
        name,
        ty: field.ty.clone(),
        vis: field.vis.clone(),
        key,
    })
}

/// A name that PostgreSQL takes without quotes, as the names of 1b: a letter or `_`, then
/// letters, digits, `_` or `$`.
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();

    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && chars.all(|char| char.is_alphanumeric() || char == '_' || char == '$')
}

/// The key: the field with `#[key]`, or the field `id`.
fn find_key(model: &Ident, columns: &[Column]) -> syn::Result<usize> {
    let marked: Vec<usize> = (0..columns.len()).filter(|&at| columns[at].key).collect();

    match marked.as_slice() {
        [at] => Ok(*at),
        [_, second, ..] => Err(syn::Error::new(
            columns[*second].field.span(),
            "a model has one key: keep `#[key]` on one field",
        )),
        [] => columns
            .iter()
            .position(|column| column.field.unraw() == "id")
            .ok_or_else(|| {
                syn::Error::new(
                    model.span(),
                    "a model needs a key: a field `id`, or `#[key]` on another field",
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_table_is_the_plural_of_the_name_in_snake_case() {
        let table = |name: &str| {
            use heck::ToSnakeCase;

            pluralizer::pluralize(&name.to_snake_case(), 2, false)
        };

        assert_eq!(table("User"), "users");
        assert_eq!(table("UserProfile"), "user_profiles");
        assert_eq!(table("Company"), "companies");
        assert_eq!(table("Person"), "people");
    }
}
