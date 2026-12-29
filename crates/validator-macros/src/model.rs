//! What the derives read from a struct: its fields, their types and their attributes.

use heck::{
    ToKebabCase, ToLowerCamelCase, ToShoutyKebabCase, ToShoutySnakeCase, ToSnakeCase,
    ToUpperCamelCase,
};
use syn::ext::IdentExt;
use syn::meta::ParseNestedMeta;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, ExprLit, Fields, GenericArgument, Ident, Lit,
    LitStr, Meta, PathArguments, Result, Type,
};

use crate::rules::{self, Rule};

/// Which derive reads the struct. They accept different attributes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Derive {
    Validate,
    Schema,
}

/// A struct with `#[derive(Validate)]` or `#[derive(Schema)]`.
pub(crate) struct Struct {
    pub ident: Ident,
    pub generics: syn::Generics,
    pub docs: Option<String>,
    pub deny_unknown: bool,
    pub rules: Vec<Expr>,
    pub fields: Vec<Field>,
}

/// One field of the struct.
pub(crate) struct Field {
    pub ident: Ident,
    pub ty: Type,
    /// The name in JSON, after `rename` and `rename_all` of serde.
    pub name: String,
    pub docs: Option<String>,
    pub shape: Shape,
    pub rules: Vec<Rule>,
    pub nullable: bool,
    pub default: Option<DefaultValue>,
    pub flatten: bool,
    pub unknown: bool,
    pub skip: bool,
    pub parse: Option<Expr>,
    pub bail: bool,
    pub example: Option<Expr>,
    /// `skip_serializing_if` of serde, so an output may leave the field out.
    pub optional_output: bool,
}

/// The default of a field that the input left out.
pub(crate) enum DefaultValue {
    /// `default`, which is `Default::default()`.
    Trait,
    /// `default = value`.
    Value(Expr),
    /// `#[serde(default = "function")]`.
    Function(syn::Path),
}

/// The type of a field, as written: the containers that the derive opens itself.
#[derive(Clone)]
pub(crate) enum Shape {
    Option(Box<Shape>),
    Sometimes(Box<Shape>),
    Vec(Box<Shape>),
    /// A `HashMap<String, T>` or a `BTreeMap<String, T>`, with its whole type.
    Map(Type, Box<Shape>),
    Box(Box<Shape>),
    Leaf(Type),
}

impl Shape {
    pub(crate) fn of(ty: &Type) -> Shape {
        let Type::Path(path) = ty else {
            return Shape::Leaf(ty.clone());
        };

        if path.qself.is_some() {
            return Shape::Leaf(ty.clone());
        }

        let Some(last) = path.path.segments.last() else {
            return Shape::Leaf(ty.clone());
        };

        let arguments: Vec<&Type> = match &last.arguments {
            PathArguments::AngleBracketed(arguments) => arguments
                .args
                .iter()
                .filter_map(|argument| match argument {
                    GenericArgument::Type(ty) => Some(ty),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };

        match (last.ident.to_string().as_str(), arguments.as_slice()) {
            ("Option", [inner]) => Shape::Option(Box::new(Shape::of(inner))),
            ("Sometimes", [inner]) => Shape::Sometimes(Box::new(Shape::of(inner))),
            ("Vec", [inner]) => Shape::Vec(Box::new(Shape::of(inner))),
            ("Box", [inner]) => Shape::Box(Box::new(Shape::of(inner))),
            ("HashMap" | "BTreeMap", [key, value]) if is_string(key) => {
                Shape::Map(ty.clone(), Box::new(Shape::of(value)))
            }
            _ => Shape::Leaf(ty.clone()),
        }
    }

    /// The shape without the outer `Option`, `Sometimes` and `Box`: where the rules apply.
    pub(crate) fn present(&self) -> &Shape {
        match self {
            Shape::Option(inner) | Shape::Sometimes(inner) | Shape::Box(inner) => inner.present(),
            other => other,
        }
    }
}

fn is_string(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == "String"))
}

impl Struct {
    pub(crate) fn parse(input: &DeriveInput, derive: Derive) -> Result<Struct> {
        let what = match derive {
            Derive::Validate => "Validate",
            Derive::Schema => "Schema",
        };

        let Data::Struct(data) = &input.data else {
            return Err(Error::new_spanned(
                &input.ident,
                format!(
                    "`{what}` works with structs. For an enum of values, use `#[derive(Enum)]`."
                ),
            ));
        };

        let Fields::Named(named) = &data.fields else {
            return Err(Error::new_spanned(
                &input.ident,
                format!("`{what}` needs a struct with named fields."),
            ));
        };

        if derive == Derive::Validate && !input.generics.params.is_empty() {
            return Err(Error::new_spanned(
                &input.generics,
                "`Validate` does not work with generic structs yet. Write the types of the fields.",
            ));
        }

        let mut rename_all = None;
        let mut deny_unknown = false;
        let mut struct_rules = Vec::new();

        for attribute in &input.attrs {
            if attribute.path().is_ident("serde") {
                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("rename_all") {
                        rename_all = Some(case(&meta.value()?.parse::<LitStr>()?)?);
                    } else if meta.path.is_ident("deny_unknown_fields") {
                        deny_unknown = true;
                    } else if meta.path.is_ident("default") && derive == Derive::Validate {
                        return Err(meta.error(
                            "Give each field its default with `#[validate(default)]` or `#[validate(default = ...)]`.",
                        ));
                    } else if is_any(&meta, &["tag", "content", "untagged", "transparent", "from", "try_from", "into", "remote"]) {
                        return Err(meta.error(format!(
                            "`{what}` does not support this option of serde, which changes the JSON of the whole struct."
                        )));
                    } else {
                        skip_value(&meta)?;
                    }

                    Ok(())
                })?;
            } else if attribute.path().is_ident("validate") {
                if derive == Derive::Schema {
                    return Err(Error::new_spanned(
                        attribute,
                        "`Schema` only documents. Use `#[derive(Validate)]` to validate.",
                    ));
                }

                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("deny_unknown_fields") {
                        deny_unknown = true;
                    } else if meta.path.is_ident("use") {
                        let content;
                        syn::parenthesized!(content in meta.input);
                        struct_rules.push(content.parse::<Expr>()?);
                    } else {
                        return Err(meta.error(
                            "A struct accepts `deny_unknown_fields` and `use(...)`. The other rules go on the fields.",
                        ));
                    }

                    Ok(())
                })?;
            }
        }

        let mut fields = Vec::new();

        for field in &named.named {
            fields.push(Field::parse(field, rename_all, derive)?);
        }

        let mut names = std::collections::HashSet::new();

        for field in &fields {
            if !field.flatten && !field.skip && !names.insert(field.name.clone()) {
                return Err(Error::new_spanned(
                    &field.ident,
                    format!("Two fields have the name `{}` in JSON.", field.name),
                ));
            }
        }

        if fields.iter().filter(|field| field.unknown).count() > 1 {
            return Err(Error::new_spanned(
                &input.ident,
                "Only one field may have `#[validate(unknown)]`.",
            ));
        }

        Ok(Struct {
            ident: input.ident.clone(),
            generics: input.generics.clone(),
            docs: docs(&input.attrs),
            deny_unknown,
            rules: struct_rules,
            fields,
        })
    }
}

impl Field {
    fn parse(field: &syn::Field, rename_all: Option<Case>, derive: Derive) -> Result<Field> {
        let Some(ident) = field.ident.clone() else {
            return Err(Error::new_spanned(field, "The field needs a name."));
        };

        let own = ident.unraw().to_string();
        let mut name = rename_all.map_or_else(|| own.clone(), |case| case.apply(&own));
        let mut model = Field {
            ident: ident.clone(),
            ty: field.ty.clone(),
            name: String::new(),
            docs: docs(&field.attrs),
            shape: Shape::of(&field.ty),
            rules: Vec::new(),
            nullable: false,
            default: None,
            flatten: false,
            unknown: false,
            skip: false,
            parse: None,
            bail: true,
            example: None,
            optional_output: false,
        };

        for attribute in &field.attrs {
            if attribute.path().is_ident("serde") {
                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("rename") {
                        name = meta.value()?.parse::<LitStr>()?.value();
                    } else if meta.path.is_ident("flatten") {
                        model.flatten = true;
                    } else if meta.path.is_ident("skip") {
                        model.skip = true;
                    } else if meta.path.is_ident("skip_deserializing") {
                        if derive == Derive::Validate {
                            model.skip = true;
                        }
                    } else if meta.path.is_ident("skip_serializing") {
                        if derive == Derive::Schema {
                            model.skip = true;
                        }
                    } else if meta.path.is_ident("skip_serializing_if") {
                        meta.value()?.parse::<LitStr>()?;
                        model.optional_output = true;
                    } else if meta.path.is_ident("default") {
                        let default = if meta.input.peek(syn::Token![=]) {
                            DefaultValue::Function(meta.value()?.parse::<LitStr>()?.parse()?)
                        } else {
                            DefaultValue::Trait
                        };
                        let optional = matches!(model.shape, Shape::Option(_) | Shape::Sometimes(_));

                        // A missing `Option` is already `None`, and `Schema` only describes.
                        if derive == Derive::Validate && !optional {
                            model.default = Some(default);
                        }
                    } else if is_any(&meta, &["with", "serialize_with", "deserialize_with", "alias", "getter"]) {
                        return Err(meta.error(
                            "This option of serde changes the JSON of the field in a way the schema cannot follow. Use a type of its own instead.",
                        ));
                    } else {
                        skip_value(&meta)?;
                    }

                    Ok(())
                })?;
            } else if attribute.path().is_ident("schema") {
                if derive == Derive::Validate {
                    return Err(Error::new_spanned(
                        attribute,
                        "In a `Validate` struct, the example goes in `#[validate(example = ...)]`.",
                    ));
                }

                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("example") {
                        model.example = Some(meta.value()?.parse::<Expr>()?);

                        Ok(())
                    } else {
                        Err(meta.error("`#[schema(...)]` accepts `example = ...`."))
                    }
                })?;
            } else if attribute.path().is_ident("validate") {
                if derive == Derive::Schema {
                    return Err(Error::new_spanned(
                        attribute,
                        "`Schema` only documents. Use `#[derive(Validate)]` to validate, or `#[schema(example = ...)]` for an example.",
                    ));
                }

                attribute.parse_nested_meta(|meta| {
                    if meta.path.is_ident("nullable") {
                        model.nullable = true;
                    } else if meta.path.is_ident("flatten") {
                        model.flatten = true;
                    } else if meta.path.is_ident("unknown") {
                        model.unknown = true;
                    } else if meta.path.is_ident("default") {
                        model.default = Some(if meta.input.peek(syn::Token![=]) {
                            DefaultValue::Value(meta.value()?.parse::<Expr>()?)
                        } else {
                            DefaultValue::Trait
                        });
                    } else if meta.path.is_ident("example") {
                        model.example = Some(meta.value()?.parse::<Expr>()?);
                    } else if meta.path.is_ident("parse") {
                        model.parse = Some(meta.value()?.parse::<Expr>()?);
                    } else if meta.path.is_ident("bail") {
                        let content;
                        syn::parenthesized!(content in meta.input);
                        model.bail = content.parse::<syn::LitBool>()?.value;
                    } else {
                        model.rules.push(rules::parse(&meta)?);
                    }

                    Ok(())
                })?;
            }
        }

        // `confirmed` looks for `<name>_confirmation`, in the case of the struct: `password`
        // of a struct in `camelCase` looks for `passwordConfirmation`.
        for rule in &mut model.rules {
            if let Rule::Confirmed(other @ None) = rule {
                let confirmation = format!("{name}_confirmation");
                let confirmation =
                    rename_all.map_or(confirmation.clone(), |case| case.apply(&confirmation));

                *other = Some(LitStr::new(&confirmation, ident.span()));
            }
        }

        model.name = name;
        model.check()?;

        Ok(model)
    }

    fn check(&self) -> Result<()> {
        let outer_option = matches!(self.shape, Shape::Option(_));
        let optional = matches!(self.shape, Shape::Option(_) | Shape::Sometimes(_));

        if self.nullable && !outer_option {
            return Err(Error::new_spanned(
                &self.ty,
                "`nullable` needs an `Option<T>`: the field must come, but may be `null`.",
            ));
        }

        if self.default.is_some() && optional {
            return Err(Error::new_spanned(
                &self.ty,
                "`default` is for a field that is not an `Option` nor a `Sometimes`.",
            ));
        }

        if self.unknown && self.flatten {
            return Err(Error::new_spanned(
                &self.ident,
                "A field cannot be `unknown` and `flatten`.",
            ));
        }

        if (self.unknown || self.flatten) && !self.rules.is_empty() {
            return Err(Error::new_spanned(
                &self.ident,
                "A field with `unknown` or `flatten` has no rules of its own.",
            ));
        }

        let span = syn::spanned::Spanned::span(&self.ty);

        for rule in &self.rules {
            rule.check(&self.shape, optional, span)?;
        }

        Ok(())
    }

    /// The name of the field that `confirmed` compares with this one.
    pub(crate) fn confirmation(&self) -> Option<String> {
        self.rules.iter().find_map(|rule| match rule {
            Rule::Confirmed(Some(other)) => Some(other.value()),
            _ => None,
        })
    }

    /// The field is left out of `required` of the schema, and may be missing.
    pub(crate) fn may_be_missing(&self) -> bool {
        matches!(self.shape, Shape::Option(_) | Shape::Sometimes(_)) && !self.nullable
            || self.default.is_some()
    }
}

fn is_any(meta: &ParseNestedMeta<'_>, names: &[&str]) -> bool {
    names.iter().any(|name| meta.path.is_ident(name))
}

/// Read and forget the value of an option of serde that only serde uses.
fn skip_value(meta: &ParseNestedMeta<'_>) -> Result<()> {
    if meta.input.peek(syn::Token![=]) {
        meta.value()?.parse::<Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in meta.input);
        content.parse::<proc_macro2::TokenStream>()?;
    }

    Ok(())
}

/// The text of the `///` of an item, without the space after each `///`.
pub(crate) fn docs(attributes: &[Attribute]) -> Option<String> {
    let lines: Vec<String> = attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("doc"))
        .filter_map(|attribute| match &attribute.meta {
            Meta::NameValue(pair) => match &pair.value {
                Expr::Lit(ExprLit {
                    lit: Lit::Str(text),
                    ..
                }) => Some(text.value()),
                _ => None,
            },
            _ => None,
        })
        .map(|line| {
            line.strip_prefix(' ')
                .unwrap_or(&line)
                .trim_end()
                .to_string()
        })
        .collect();

    let text = lines.join("\n").trim().to_string();

    (!text.is_empty()).then_some(text)
}

/// The `rename_all` of serde.
#[derive(Clone, Copy)]
pub(crate) enum Case {
    Lower,
    Upper,
    Pascal,
    Camel,
    Snake,
    ScreamingSnake,
    Kebab,
    ScreamingKebab,
}

fn case(text: &LitStr) -> Result<Case> {
    Ok(match text.value().as_str() {
        "lowercase" => Case::Lower,
        "UPPERCASE" => Case::Upper,
        "PascalCase" => Case::Pascal,
        "camelCase" => Case::Camel,
        "snake_case" => Case::Snake,
        "SCREAMING_SNAKE_CASE" => Case::ScreamingSnake,
        "kebab-case" => Case::Kebab,
        "SCREAMING-KEBAB-CASE" => Case::ScreamingKebab,
        _ => {
            return Err(Error::new_spanned(
                text,
                "Use one of the cases of serde: `camelCase`, `snake_case`, `PascalCase`, `kebab-case`, `lowercase`, `UPPERCASE`, `SCREAMING_SNAKE_CASE` or `SCREAMING-KEBAB-CASE`.",
            ));
        }
    })
}

impl Case {
    fn apply(self, name: &str) -> String {
        match self {
            Case::Lower => name.to_lowercase(),
            Case::Upper => name.to_uppercase(),
            Case::Pascal => name.to_upper_camel_case(),
            Case::Camel => name.to_lower_camel_case(),
            Case::Snake => name.to_snake_case(),
            Case::ScreamingSnake => name.to_shouty_snake_case(),
            Case::Kebab => name.to_kebab_case(),
            Case::ScreamingKebab => name.to_shouty_kebab_case(),
        }
    }
}
