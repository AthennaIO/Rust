//! The rules of `#[validate(...)]`: how each one is read, where it may go and the code it
//! writes for the validation and for the schema.

use proc_macro2::TokenStream;
use quote::quote;
use syn::meta::ParseNestedMeta;
use syn::parse::ParseStream;
use syn::{Error, Expr, ExprArray, LitInt, LitStr, Result, Token};

use crate::model::Shape;

/// One rule of a field.
#[derive(Clone)]
pub(crate) enum Rule {
    // Transforms of texts.
    Trim,
    ToLowerCase,
    ToUpperCase,
    ToCamelCase,
    Escape,

    // Sizes of texts, lists and maps.
    MinLength(Expr),
    MaxLength(Expr),
    FixedLength(Expr),

    // Formats of texts.
    Email,
    Url,
    Uuid(Vec<LitInt>),
    Regex(LitStr),
    Alpha(Letters),
    AlphaNumeric(Letters),
    Ascii,
    IpAddress(Option<LitInt>),
    HexCode,
    Jwt,
    Coordinates,
    StartsWith(Expr),
    EndsWith(Expr),

    // Choices.
    In(Expr),
    NotIn(Expr),
    Literal(Expr),

    // Other fields.
    Confirmed(Option<LitStr>),
    SameAs(LitStr),
    NotSameAs(LitStr),

    // Numbers.
    Min(Expr),
    Max(Expr),
    Range(Expr, Expr),
    Positive,
    Negative,
    Decimal(LitInt, Option<LitInt>),
    WithoutDecimals,

    // Booleans.
    Accepted,

    // Lists.
    NotEmpty,
    Distinct(Option<LitStr>),
    Compact,
    Each(Vec<Rule>),

    // When an `Option` is required.
    RequiredWhen(LitStr, LitStr, Expr),
    RequiredIfExists(Vec<LitStr>),
    RequiredIfAnyExists(Vec<LitStr>),
    RequiredIfMissing(Vec<LitStr>),
    RequiredIfAnyMissing(Vec<LitStr>),

    // Files.
    File,
    Image,
    Mimes(Vec<LitStr>),
    Extensions(Vec<LitStr>),
    MinKilobytes(Expr),
    MaxKilobytes(Expr),

    // A rule of the project.
    Use(Expr),
}

/// The options of `alpha` and `alpha_numeric`: the characters that they also accept.
#[derive(Clone, Copy, Default)]
pub(crate) struct Letters {
    spaces: bool,
    dashes: bool,
    underscores: bool,
}

fn letters(meta: &ParseNestedMeta<'_>) -> Result<Letters> {
    let mut letters = Letters::default();

    if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|option| {
            if option.path.is_ident("allow_spaces") {
                letters.spaces = true;
            } else if option.path.is_ident("allow_dashes") {
                letters.dashes = true;
            } else if option.path.is_ident("allow_underscores") {
                letters.underscores = true;
            } else {
                return Err(option.error(
                    "The options are `allow_spaces`, `allow_dashes` and `allow_underscores`.",
                ));
            }

            Ok(())
        })?;
    }

    Ok(letters)
}

const NAMES: &str = "trim, to_lower_case, to_upper_case, to_camel_case, escape, min_length, max_length, fixed_length, email, url, uuid, regex, alpha, alpha_numeric, ascii, ip_address, hex_code, jwt, coordinates, starts_with, ends_with, in, not_in, literal, confirmed, same_as, not_same_as, min, max, range, positive, negative, decimal, without_decimals, accepted, not_empty, distinct, compact, each, required_when, required_if_exists, required_if_any_exists, required_if_missing, required_if_any_missing, file, image, mimes, extensions, min_kilobytes, max_kilobytes, use, nullable, default, parse, bail, flatten and unknown";

fn parens<T>(
    meta: &ParseNestedMeta<'_>,
    read: impl FnOnce(ParseStream<'_>) -> Result<T>,
) -> Result<T> {
    let content;
    syn::parenthesized!(content in meta.input);
    let value = read(&content)?;

    if !content.is_empty() {
        return Err(content.error("Unexpected text after the value of the rule."));
    }

    Ok(value)
}

/// Texts, as `"pdf", "video/*"`, or a list of them.
fn texts(input: ParseStream<'_>) -> Result<Vec<LitStr>> {
    let texts = match input.peek(syn::token::Bracket) {
        true => names(input)?,
        false => syn::punctuated::Punctuated::<LitStr, Token![,]>::parse_terminated(input)?
            .into_iter()
            .collect(),
    };

    if texts.is_empty() {
        return Err(input.error("Write at least one text, as `\"pdf\"`."));
    }

    Ok(texts)
}

fn names(input: ParseStream<'_>) -> Result<Vec<LitStr>> {
    if input.peek(LitStr) {
        return Ok(vec![input.parse()?]);
    }

    let array: ExprArray = input.parse()?;
    array
        .elems
        .iter()
        .map(|element| match element {
            Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(text),
                ..
            }) => Ok(text.clone()),
            other => Err(Error::new_spanned(
                other,
                "Write the names of the fields as texts.",
            )),
        })
        .collect()
}

/// Read one rule of `#[validate(...)]`.
pub(crate) fn parse(meta: &ParseNestedMeta<'_>) -> Result<Rule> {
    let Some(ident) = meta.path.get_ident() else {
        return Err(meta.error(format!("Unknown rule. The rules are {NAMES}.")));
    };

    Ok(match ident.to_string().as_str() {
        "trim" => Rule::Trim,
        "to_lower_case" => Rule::ToLowerCase,
        "to_upper_case" => Rule::ToUpperCase,
        "to_camel_case" => Rule::ToCamelCase,
        "escape" => Rule::Escape,
        "min_length" => Rule::MinLength(parens(meta, |input| input.parse())?),
        "max_length" => Rule::MaxLength(parens(meta, |input| input.parse())?),
        "fixed_length" => Rule::FixedLength(parens(meta, |input| input.parse())?),
        "email" => Rule::Email,
        "url" => Rule::Url,
        "uuid" => {
            let versions = if meta.input.peek(syn::token::Paren) {
                parens(meta, |input| {
                    let versions =
                        syn::punctuated::Punctuated::<LitInt, Token![,]>::parse_terminated(input)?;
                    Ok(versions.into_iter().collect())
                })?
            } else {
                Vec::new()
            };

            for version in &versions {
                if !(1..=8).contains(&version.base10_parse::<u8>()?) {
                    return Err(Error::new_spanned(
                        version,
                        "The versions of a UUID go from 1 to 8.",
                    ));
                }
            }

            Rule::Uuid(versions)
        }
        "regex" => {
            let pattern: LitStr = parens(meta, |input| input.parse())?;

            if let Err(error) = regex::Regex::new(&pattern.value()) {
                return Err(Error::new_spanned(
                    &pattern,
                    format!("The pattern is not valid: {error}"),
                ));
            }

            Rule::Regex(pattern)
        }
        "alpha" => Rule::Alpha(letters(meta)?),
        "alpha_numeric" => Rule::AlphaNumeric(letters(meta)?),
        "ascii" => Rule::Ascii,
        "ip_address" => {
            if meta.input.peek(syn::token::Paren) {
                let version: LitInt = parens(meta, |input| input.parse())?;

                if !["4", "6"].contains(&version.base10_digits()) {
                    return Err(Error::new_spanned(
                        &version,
                        "The version of an IP address is 4 or 6.",
                    ));
                }

                Rule::IpAddress(Some(version))
            } else {
                Rule::IpAddress(None)
            }
        }
        "hex_code" => Rule::HexCode,
        "jwt" => Rule::Jwt,
        "coordinates" => Rule::Coordinates,
        "starts_with" => Rule::StartsWith(parens(meta, |input| input.parse())?),
        "ends_with" => Rule::EndsWith(parens(meta, |input| input.parse())?),
        "in" => Rule::In(parens(meta, |input| input.parse())?),
        "not_in" => Rule::NotIn(parens(meta, |input| input.parse())?),
        "literal" => Rule::Literal(parens(meta, |input| input.parse())?),
        "confirmed" => {
            if meta.input.peek(syn::token::Paren) {
                Rule::Confirmed(Some(parens(meta, |input| input.parse())?))
            } else {
                Rule::Confirmed(None)
            }
        }
        "same_as" => Rule::SameAs(parens(meta, |input| input.parse())?),
        "not_same_as" => Rule::NotSameAs(parens(meta, |input| input.parse())?),
        "min" => Rule::Min(parens(meta, |input| input.parse())?),
        "max" => Rule::Max(parens(meta, |input| input.parse())?),
        "range" => {
            let (min, max) = parens(meta, |input| {
                let min: Expr = input.parse()?;
                input.parse::<Token![,]>()?;
                Ok((min, input.parse()?))
            })?;
            Rule::Range(min, max)
        }
        "positive" => Rule::Positive,
        "negative" => Rule::Negative,
        "decimal" => {
            let (min, max) = parens(meta, |input| {
                let min: LitInt = input.parse()?;
                let max = if input.peek(Token![,]) {
                    input.parse::<Token![,]>()?;
                    Some(input.parse()?)
                } else {
                    None
                };
                Ok((min, max))
            })?;
            Rule::Decimal(min, max)
        }
        "without_decimals" => Rule::WithoutDecimals,
        "accepted" => Rule::Accepted,
        "not_empty" => Rule::NotEmpty,
        "distinct" => {
            if meta.input.peek(syn::token::Paren) {
                Rule::Distinct(Some(parens(meta, |input| input.parse())?))
            } else {
                Rule::Distinct(None)
            }
        }
        "compact" => Rule::Compact,
        "each" => {
            let mut rules = Vec::new();
            meta.parse_nested_meta(|meta| {
                rules.push(parse(&meta)?);
                Ok(())
            })?;
            Rule::Each(rules)
        }
        "required_when" => {
            let (field, operator, value) = parens(meta, |input| {
                let field: LitStr = input.parse()?;
                input.parse::<Token![,]>()?;
                let operator: LitStr = input.parse()?;
                input.parse::<Token![,]>()?;
                Ok((field, operator, input.parse::<Expr>()?))
            })?;

            if !["=", "!=", "in", "not_in", ">", "<", ">=", "<="]
                .contains(&operator.value().as_str())
            {
                return Err(Error::new_spanned(
                    &operator,
                    "The operator is one of `=`, `!=`, `in`, `not_in`, `>`, `<`, `>=` and `<=`.",
                ));
            }

            Rule::RequiredWhen(field, operator, value)
        }
        "required_if_exists" => Rule::RequiredIfExists(parens(meta, names)?),
        "required_if_any_exists" => Rule::RequiredIfAnyExists(parens(meta, names)?),
        "required_if_missing" => Rule::RequiredIfMissing(parens(meta, names)?),
        "required_if_any_missing" => Rule::RequiredIfAnyMissing(parens(meta, names)?),
        "file" => Rule::File,
        "image" => Rule::Image,
        "mimes" => Rule::Mimes(parens(meta, texts)?),
        "extensions" => Rule::Extensions(parens(meta, texts)?),
        "min_kilobytes" => Rule::MinKilobytes(parens(meta, |input| input.parse())?),
        "max_kilobytes" => Rule::MaxKilobytes(parens(meta, |input| input.parse())?),
        "use" => Rule::Use(parens(meta, |input| input.parse())?),
        _ => return Err(meta.error(format!("Unknown rule. The rules are {NAMES}."))),
    })
}

impl Rule {
    fn name(&self) -> &'static str {
        match self {
            Rule::Trim => "trim",
            Rule::ToLowerCase => "to_lower_case",
            Rule::ToUpperCase => "to_upper_case",
            Rule::ToCamelCase => "to_camel_case",
            Rule::Escape => "escape",
            Rule::MinLength(_) => "min_length",
            Rule::MaxLength(_) => "max_length",
            Rule::FixedLength(_) => "fixed_length",
            Rule::Email => "email",
            Rule::Url => "url",
            Rule::Uuid(_) => "uuid",
            Rule::Regex(_) => "regex",
            Rule::Alpha(_) => "alpha",
            Rule::AlphaNumeric(_) => "alpha_numeric",
            Rule::Ascii => "ascii",
            Rule::IpAddress(_) => "ip_address",
            Rule::HexCode => "hex_code",
            Rule::Jwt => "jwt",
            Rule::Coordinates => "coordinates",
            Rule::StartsWith(_) => "starts_with",
            Rule::EndsWith(_) => "ends_with",
            Rule::In(_) => "in",
            Rule::NotIn(_) => "not_in",
            Rule::Literal(_) => "literal",
            Rule::Confirmed(_) => "confirmed",
            Rule::SameAs(_) => "same_as",
            Rule::NotSameAs(_) => "not_same_as",
            Rule::Min(_) => "min",
            Rule::Max(_) => "max",
            Rule::Range(..) => "range",
            Rule::Positive => "positive",
            Rule::Negative => "negative",
            Rule::Decimal(..) => "decimal",
            Rule::WithoutDecimals => "without_decimals",
            Rule::Accepted => "accepted",
            Rule::NotEmpty => "not_empty",
            Rule::Distinct(_) => "distinct",
            Rule::Compact => "compact",
            Rule::Each(_) => "each",
            Rule::RequiredWhen(..) => "required_when",
            Rule::RequiredIfExists(_) => "required_if_exists",
            Rule::File => "file",
            Rule::Image => "image",
            Rule::Mimes(_) => "mimes",
            Rule::Extensions(_) => "extensions",
            Rule::MinKilobytes(_) => "min_kilobytes",
            Rule::MaxKilobytes(_) => "max_kilobytes",
            Rule::RequiredIfAnyExists(_) => "required_if_any_exists",
            Rule::RequiredIfMissing(_) => "required_if_missing",
            Rule::RequiredIfAnyMissing(_) => "required_if_any_missing",
            Rule::Use(_) => "use",
        }
    }

    pub(crate) fn is_presence(&self) -> bool {
        matches!(
            self,
            Rule::RequiredWhen(..)
                | Rule::RequiredIfExists(_)
                | Rule::RequiredIfAnyExists(_)
                | Rule::RequiredIfMissing(_)
                | Rule::RequiredIfAnyMissing(_)
        )
    }

    /// Rules that compare the field with another one of the same object.
    fn needs_siblings(&self) -> bool {
        matches!(
            self,
            Rule::Confirmed(_) | Rule::SameAs(_) | Rule::NotSameAs(_)
        )
    }

    /// A rule of files, which checks each file of a list.
    pub(crate) fn is_file(&self) -> bool {
        matches!(
            self,
            Rule::File
                | Rule::Image
                | Rule::Mimes(_)
                | Rule::Extensions(_)
                | Rule::MinKilobytes(_)
                | Rule::MaxKilobytes(_)
        )
    }

    /// Check that the rule fits the type of the field.
    pub(crate) fn check(
        &self,
        shape: &Shape,
        optional: bool,
        span: proc_macro2::Span,
    ) -> Result<()> {
        let error = |message: String| Err(Error::new(span, message));
        let present = shape.present();
        let collection = matches!(present, Shape::Vec(_) | Shape::Map(..));

        match self {
            Rule::Each(rules) => {
                let inner =
                    match present {
                        Shape::Vec(inner) | Shape::Map(_, inner) => inner,
                        _ => return error(
                            "`each(...)` needs a field of type `Vec<T>` or `HashMap<String, T>`."
                                .into(),
                        ),
                    };

                for rule in rules {
                    if rule.is_presence() || rule.needs_siblings() {
                        return error(format!("`{}` does not go inside `each(...)`.", rule.name()));
                    }

                    rule.check(inner, matches!(**inner, Shape::Option(_)), span)?;
                }

                Ok(())
            }
            rule if rule.is_presence() => {
                if optional && matches!(shape, Shape::Option(_)) {
                    Ok(())
                } else {
                    error(format!(
                        "`{}` makes an `Option<T>` required. The field is required already.",
                        rule.name()
                    ))
                }
            }
            Rule::NotEmpty | Rule::Compact | Rule::Distinct(_) => {
                if matches!(present, Shape::Vec(_)) {
                    Ok(())
                } else {
                    error(format!("`{}` needs a field of type `Vec<T>`.", self.name()))
                }
            }
            Rule::MinLength(_) | Rule::MaxLength(_) | Rule::FixedLength(_) | Rule::Use(_) => Ok(()),
            // A rule of files checks each file of a list.
            rule if rule.is_file() => {
                if matches!(present, Shape::Map(..)) {
                    error(format!(
                        "`{}` needs a field of a file, as `UploadedFile`, or a `Vec` of them.",
                        rule.name()
                    ))
                } else {
                    Ok(())
                }
            }
            rule if collection => error(format!(
                "`{}` checks one value. For the items of a list or of a map, write `each({})`.",
                rule.name(),
                rule.name()
            )),
            _ => Ok(()),
        }
    }

    /// The code that checks or changes `__value`, the value read, of type `&mut T`.
    ///
    /// `__raw` is the JSON of the field and `__object` the object around it, when
    /// `siblings` is true.
    pub(crate) fn check_code(&self, v: &TokenStream, field: &str, number: bool) -> TokenStream {
        let rules = quote!(#v::__private::rules);

        match self {
            Rule::Trim => quote!(#rules::trim(&mut __value);),
            Rule::ToLowerCase => quote!(#rules::to_lower_case(&mut __value);),
            Rule::ToUpperCase => quote!(#rules::to_upper_case(&mut __value);),
            Rule::ToCamelCase => quote!(#rules::to_camel_case(&mut __value);),
            Rule::Escape => quote!(#rules::escape(&mut __value);),
            Rule::MinLength(min) => quote!(#rules::min_length(&__value, (#min) as usize, __cx);),
            Rule::MaxLength(max) => quote!(#rules::max_length(&__value, (#max) as usize, __cx);),
            Rule::FixedLength(size) => {
                quote!(#rules::fixed_length(&__value, (#size) as usize, __cx);)
            }
            Rule::Email => quote!(#rules::email(&__value, __cx);),
            Rule::File => quote!(#rules::file(&__value, __cx);),
            Rule::Image => quote!(#rules::image(&__value, __cx);),
            Rule::Mimes(types) => quote!(#rules::mimes(&__value, &[#(#types),*], __cx);),
            Rule::Extensions(extensions) => {
                quote!(#rules::extensions(&__value, &[#(#extensions),*], __cx);)
            }
            Rule::MinKilobytes(min) => {
                quote!(#rules::min_kilobytes(&__value, (#min) as u64, __cx);)
            }
            Rule::MaxKilobytes(max) => {
                quote!(#rules::max_kilobytes(&__value, (#max) as u64, __cx);)
            }
            Rule::Url => quote!(#rules::url(&__value, __cx);),
            Rule::Uuid(versions) => quote!(#rules::uuid(&__value, &[#(#versions),*], __cx);),
            Rule::Regex(pattern) => quote! {{
                static __PATTERN: ::std::sync::LazyLock<::std::result::Result<#v::__private::regex::Regex, #v::__private::regex::Error>> =
                    ::std::sync::LazyLock::new(|| #v::__private::regex::Regex::new(#pattern));
                #rules::regex(&__value, &__PATTERN, __cx);
            }},
            Rule::Alpha(letters) => {
                let Letters {
                    spaces,
                    dashes,
                    underscores,
                } = letters;
                quote!(#rules::alpha(&__value, [#spaces, #dashes, #underscores], __cx);)
            }
            Rule::AlphaNumeric(letters) => {
                let Letters {
                    spaces,
                    dashes,
                    underscores,
                } = letters;
                quote!(#rules::alpha_numeric(&__value, [#spaces, #dashes, #underscores], __cx);)
            }
            Rule::Ascii => quote!(#rules::ascii(&__value, __cx);),
            Rule::IpAddress(version) => {
                let version = version
                    .as_ref()
                    .map_or_else(|| quote!(0), |version| quote!(#version));
                quote!(#rules::ip_address(&__value, #version, __cx);)
            }
            Rule::HexCode => quote!(#rules::hex_code(&__value, __cx);),
            Rule::Jwt => quote!(#rules::jwt(&__value, __cx);),
            Rule::Coordinates => quote!(#rules::coordinates(&__value, __cx);),
            Rule::StartsWith(text) => quote!(#rules::starts_with(&__value, #text, __cx);),
            Rule::EndsWith(text) => quote!(#rules::ends_with(&__value, #text, __cx);),
            Rule::In(choices) if number => {
                quote!(#rules::is_in_numbers(&__value, &(#choices)[..], __cx);)
            }
            Rule::In(choices) => quote!(#rules::is_in(&__value, &(#choices)[..], __cx);),
            Rule::NotIn(choices) => quote!(#rules::not_in(&__value, &(#choices)[..], __cx);),
            Rule::Literal(expected) => quote!(#rules::literal(&__value, &#expected, __cx);),
            Rule::Confirmed(other) => {
                let other = other
                    .as_ref()
                    .map_or_else(|| format!("{field}_confirmation"), LitStr::value);
                quote!(#rules::confirmed(__raw, __object.get(#other), #other, __cx);)
            }
            Rule::SameAs(other) => {
                quote!(#rules::same_as(__raw, __object.get(#other), #other, __cx);)
            }
            Rule::NotSameAs(other) => {
                quote!(#rules::not_same_as(__raw, __object.get(#other), #other, __cx);)
            }
            Rule::Min(min) => quote!(#rules::min(&__value, (#min) as f64, __cx);),
            Rule::Max(max) => quote!(#rules::max(&__value, (#max) as f64, __cx);),
            Rule::Range(min, max) => {
                quote!(#rules::range(&__value, (#min) as f64, (#max) as f64, __cx);)
            }
            Rule::Positive => quote!(#rules::positive(&__value, __cx);),
            Rule::Negative => quote!(#rules::negative(&__value, __cx);),
            Rule::Decimal(min, max) => {
                let max = max.as_ref().unwrap_or(min);
                quote!(#rules::decimal(&__value, #min, #max, __cx);)
            }
            Rule::WithoutDecimals => quote!(#rules::without_decimals(&__value, __cx);),
            Rule::Accepted => quote!(#rules::accepted(&__value, __cx);),
            Rule::Use(rule) => quote! {
                if !__cx.failed() {
                    let __rule = #rule;
                    let mut __field = #v::__private::Field::new(__cx);
                    let __result = #v::ValidationRule::validate(&__rule, &__value, &mut __field).await;
                    __field.finish(__cx);
                    if let ::std::result::Result::Err(__error) = __result {
                        __cx.fail(__error);
                    }
                }
            },
            // The others run on the list itself, or decide if the field is required.
            _ => quote!(),
        }
    }

    /// The code that adds the rule to `__schema`, a `serde_json::Value`.
    pub(crate) fn schema_code(&self, v: &TokenStream) -> TokenStream {
        let schema = quote!(#v::__private::schema);

        match self {
            Rule::MinLength(min) => quote!(#schema::length(&mut __schema, "min", (#min) as u64);),
            Rule::MaxLength(max) => quote!(#schema::length(&mut __schema, "max", (#max) as u64);),
            Rule::FixedLength(size) => quote! {
                #schema::length(&mut __schema, "min", (#size) as u64);
                #schema::length(&mut __schema, "max", (#size) as u64);
            },
            Rule::NotEmpty => quote!(#schema::length(&mut __schema, "min", 1);),
            Rule::Email => quote!(#schema::set(&mut __schema, "format", "email");),
            Rule::Uuid(_) => quote!(#schema::set(&mut __schema, "format", "uuid");),
            Rule::Regex(pattern) => quote!(#schema::set(&mut __schema, "pattern", #pattern);),
            Rule::In(choices) => quote!(#schema::choices(&mut __schema, &(#choices)[..]);),
            Rule::NotIn(choices) => quote!(#schema::not_in(&mut __schema, &(#choices)[..]);),
            Rule::Literal(expected) => quote!(#schema::literal(&mut __schema, &#expected);),
            Rule::Min(min) => quote!(#schema::number(&mut __schema, "minimum", (#min) as f64);),
            Rule::Max(max) => quote!(#schema::number(&mut __schema, "maximum", (#max) as f64);),
            Rule::Range(min, max) => quote! {
                #schema::number(&mut __schema, "minimum", (#min) as f64);
                #schema::number(&mut __schema, "maximum", (#max) as f64);
            },
            Rule::Positive => quote!(#schema::number(&mut __schema, "exclusiveMinimum", 0.0);),
            Rule::Negative => quote!(#schema::number(&mut __schema, "exclusiveMaximum", 0.0);),
            Rule::WithoutDecimals => quote!(#schema::integer(&mut __schema);),
            Rule::Distinct(None) => quote!(#schema::set(&mut __schema, "uniqueItems", true);),
            Rule::Accepted => quote!(#schema::literal(&mut __schema, &true);),
            _ => quote!(),
        }
    }
}

/// The code that tells if an `Option` is required, from the other fields of `__object`.
pub(crate) fn presence_code(rules: &[Rule], v: &TokenStream) -> TokenStream {
    let presence = quote!(#v::__private::presence);
    let checks: Vec<TokenStream> = rules
        .iter()
        .filter_map(|rule| {
            Some(match rule {
                Rule::RequiredWhen(field, operator, value) => quote! {
                    #presence::when(__object.get(#field), #operator, &#v::__private::serde_json::json!(#value))
                },
                Rule::RequiredIfExists(fields) => quote!(#presence::all_exist(__object, &[#(#fields),*])),
                Rule::RequiredIfAnyExists(fields) => quote!(#presence::any_exists(__object, &[#(#fields),*])),
                Rule::RequiredIfMissing(fields) => quote!(#presence::all_missing(__object, &[#(#fields),*])),
                Rule::RequiredIfAnyMissing(fields) => quote!(#presence::any_missing(__object, &[#(#fields),*])),
                _ => return None,
            })
        })
        .collect();

    if checks.is_empty() {
        quote!(false)
    } else {
        quote!(#(#checks)||*)
    }
}

#[cfg(test)]
mod tests {
    use super::texts;
    use syn::parse::Parser;

    #[test]
    fn the_types_of_files_are_never_empty() {
        let read = |source: &str| {
            texts
                .parse_str(source)
                .map(|texts| texts.iter().map(syn::LitStr::value).collect::<Vec<_>>())
        };

        assert_eq!(read(r#""pdf", "image/*""#).unwrap(), ["pdf", "image/*"]);
        assert_eq!(read(r#"["csv"]"#).unwrap(), ["csv"]);
        assert!(read("").is_err());
        assert!(read("[]").is_err());
    }
}
