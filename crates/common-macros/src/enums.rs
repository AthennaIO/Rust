use std::collections::HashSet;

use heck::{
    ToKebabCase, ToLowerCamelCase, ToShoutyKebabCase, ToShoutySnakeCase, ToSnakeCase,
    ToUpperCamelCase,
};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Attribute, Data, DeriveInput, Error, Fields, LitStr, Result, Variant};

use crate::krate;

pub(crate) fn derive(input: DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;
    let Data::Enum(data) = &input.data else {
        return Err(Error::new_spanned(name, "`Enum` only works with enums."));
    };

    if data.variants.is_empty() {
        return Err(Error::new_spanned(name, "`Enum` needs at least one value."));
    }

    let case = Case::from(&input.attrs)?;
    let mut texts = Vec::new();
    let mut seen = HashSet::new();

    for variant in &data.variants {
        let text = text(variant, case)?;

        if !seen.insert(text.clone()) {
            return Err(Error::new_spanned(
                &variant.ident,
                format!(
                    "Two values have the same text, `{text}`. Change one with `#[value(\"...\")]`."
                ),
            ));
        }

        texts.push(text);
    }

    let common = krate::common();
    let values: Vec<_> = data.variants.iter().map(|variant| &variant.ident).collect();
    let keys = values.iter().map(ToString::to_string);

    Ok(quote! {
        #[automatically_derived]
        impl #common::Enum for #name {
            const VALUES: &'static [Self] = &[#(Self::#values),*];
            const KEYS: &'static [&'static str] = &[#(#keys),*];

            fn as_str(&self) -> &'static str {
                match self {
                    #(Self::#values => #texts,)*
                }
            }
        }

        #[automatically_derived]
        impl ::std::fmt::Display for #name {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.pad(#common::Enum::as_str(self))
            }
        }

        #[automatically_derived]
        impl ::std::str::FromStr for #name {
            type Err = #common::CommonError;

            fn from_str(text: &str) -> ::std::result::Result<Self, Self::Err> {
                #common::__private::parse_enum(text)
            }
        }

        #[automatically_derived]
        impl #common::__private::serde::Serialize for #name {
            fn serialize<S: #common::__private::serde::Serializer>(
                &self,
                serializer: S,
            ) -> ::std::result::Result<S::Ok, S::Error> {
                serializer.serialize_str(#common::Enum::as_str(self))
            }
        }

        #[automatically_derived]
        impl<'de> #common::__private::serde::Deserialize<'de> for #name {
            fn deserialize<D: #common::__private::serde::Deserializer<'de>>(
                deserializer: D,
            ) -> ::std::result::Result<Self, D::Error> {
                #common::__private::deserialize_enum(deserializer)
            }
        }
    })
}

/// Get the text of a value: the one in `#[value("...")]`, or its name in the right case.
fn text(variant: &Variant, case: Case) -> Result<String> {
    if !matches!(variant.fields, Fields::Unit) {
        return Err(Error::new_spanned(
            variant,
            format!(
                "`Enum` only works with values that carry no data, and `{}` has fields.",
                variant.ident
            ),
        ));
    }

    let chosen = variant
        .attrs
        .iter()
        .find(|attribute| attribute.path().is_ident("value"));

    match chosen {
        Some(attribute) => attribute
            .parse_args::<LitStr>()
            .map(|text| text.value())
            .map_err(|_| {
                Error::new_spanned(
                    attribute,
                    "Write the text of the value, as in `#[value(\"paid\")]`.",
                )
            }),
        None => Ok(case.apply(&variant.ident.to_string())),
    }
}

#[derive(Clone, Copy)]
enum Case {
    Lower,
    Upper,
    Pascal,
    Camel,
    Snake,
    ScreamingSnake,
    Kebab,
    ScreamingKebab,
}

impl Case {
    /// Same names that serde uses in `rename_all`.
    const NAMES: [(&'static str, Self); 8] = [
        ("lowercase", Self::Lower),
        ("UPPERCASE", Self::Upper),
        ("PascalCase", Self::Pascal),
        ("camelCase", Self::Camel),
        ("snake_case", Self::Snake),
        ("SCREAMING_SNAKE_CASE", Self::ScreamingSnake),
        ("kebab-case", Self::Kebab),
        ("SCREAMING-KEBAB-CASE", Self::ScreamingKebab),
    ];

    fn from(attributes: &[Attribute]) -> Result<Self> {
        let mut case = Self::Snake;

        for attribute in attributes
            .iter()
            .filter(|attribute| attribute.path().is_ident("values"))
        {
            attribute.parse_nested_meta(|meta| {
                if !meta.path.is_ident("rename_all") {
                    return Err(meta.error("The only option of `values` is `rename_all`."));
                }

                let name: LitStr = meta.value()?.parse()?;
                let found = Self::NAMES.iter().find(|(other, _)| *other == name.value());

                case = found.map(|(_, case)| *case).ok_or_else(|| {
                    let names = Self::NAMES.map(|(name, _)| name).join(", ");

                    Error::new_spanned(&name, format!("Use one of: {names}."))
                })?;

                Ok(())
            })?;
        }

        Ok(case)
    }

    fn apply(self, name: &str) -> String {
        match self {
            Self::Lower => name.to_lowercase(),
            Self::Upper => name.to_uppercase(),
            Self::Pascal => name.to_upper_camel_case(),
            Self::Camel => name.to_lower_camel_case(),
            Self::Snake => name.to_snake_case(),
            Self::ScreamingSnake => name.to_shouty_snake_case(),
            Self::Kebab => name.to_kebab_case(),
            Self::ScreamingKebab => name.to_shouty_kebab_case(),
        }
    }
}

#[cfg(test)]
mod tests {
    use syn::{DeriveInput, parse_quote};

    use super::{Case, derive};

    fn error(input: DeriveInput) -> String {
        derive(input).unwrap_err().to_string()
    }

    #[test]
    fn says_what_is_wrong() {
        let errors = [
            (
                error(parse_quote!(
                    struct Status;
                )),
                "`Enum` only works with enums.",
            ),
            (
                error(parse_quote!(
                    enum Status {}
                )),
                "`Enum` needs at least one value.",
            ),
            (
                error(parse_quote!(
                    enum Status {
                        Paid(u8),
                    }
                )),
                "`Enum` only works with values that carry no data, and `Paid` has fields.",
            ),
            (
                error(parse_quote!(
                    enum Status {
                        Paid,
                        #[value("paid")]
                        Done,
                    }
                )),
                "Two values have the same text, `paid`. Change one with `#[value(\"...\")]`.",
            ),
            (
                error(parse_quote!(
                    enum Status {
                        #[value(paid)]
                        Paid,
                    }
                )),
                "Write the text of the value, as in `#[value(\"paid\")]`.",
            ),
            (
                error(parse_quote!(
                    #[values(case = "UPPERCASE")]
                    enum Status {
                        Paid,
                    }
                )),
                "The only option of `values` is `rename_all`.",
            ),
        ];

        for (found, expected) in errors {
            assert_eq!(found, expected);
        }

        let unknown_case = error(parse_quote!(
            #[values(rename_all = "upper")]
            enum Status {
                Paid,
            }
        ));

        assert!(unknown_case.starts_with("Use one of: lowercase, UPPERCASE"));
    }

    #[test]
    fn writes_in_every_case_as_serde() {
        let texts = [
            "waitingpayment",
            "WAITINGPAYMENT",
            "WaitingPayment",
            "waitingPayment",
            "waiting_payment",
            "WAITING_PAYMENT",
            "waiting-payment",
            "WAITING-PAYMENT",
        ];

        for ((_, case), expected) in Case::NAMES.into_iter().zip(texts) {
            assert_eq!(case.apply("WaitingPayment"), expected);
        }
    }
}
