use heck::ToShoutySnakeCase;
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};
use syn::{Attribute, Data, DeriveInput, Error, Fields, Ident, LitInt, LitStr, Result};

use crate::krate;

pub(crate) fn derive(input: DeriveInput) -> Result<TokenStream> {
    let name = &input.ident;

    if !input.generics.params.is_empty() {
        return Err(Error::new_spanned(
            &input.generics,
            "`Exception` does not work with generic errors. Use a type without `<...>`.",
        ));
    }

    let common = krate::common();
    let cases = match &input.data {
        Data::Enum(data) => data
            .variants
            .iter()
            .map(|variant| {
                let ident = &variant.ident;

                Case {
                    path: quote!(#name::#ident),
                    code: default_code(&[name, ident]),
                    attributes: &variant.attrs,
                    fields: &variant.fields,
                }
                .arm(&common)
            })
            .collect::<Result<Vec<_>>>()?,
        Data::Struct(data) => vec![
            Case {
                path: quote!(#name),
                code: default_code(&[name]),
                attributes: &input.attrs,
                fields: &data.fields,
            }
            .arm(&common)?,
        ],
        Data::Union(_) => {
            return Err(Error::new_spanned(
                name,
                "`Exception` only works with enums and structs.",
            ));
        }
    };

    // The project did not write this code, so it must not receive warnings about it.
    Ok(quote! {
        #[allow(unused_assignments, unused_variables, clippy::all)]
        const _: () = {
            fn describe(error: &#name) -> #common::__private::Description {
                match error {
                    #(#cases)*
                }
            }

            #common::__private::describe_error!(#common, #name, describe);
        };
    })
}

/// One thing that can go wrong: a case of an enum, or a whole struct.
struct Case<'a> {
    path: TokenStream,
    code: String,
    attributes: &'a [Attribute],
    fields: &'a Fields,
}

impl Case<'_> {
    /// Write the arm of the `match` that describes this case.
    fn arm(&self, common: &TokenStream) -> Result<TokenStream> {
        let options = Options::from(self.attributes)?;
        let path = &self.path;
        let pattern = self.pattern();
        let status = options.status.unwrap_or(500);
        let code = options.code.unwrap_or_else(|| self.code.clone());
        let help = match options.help {
            Some(help) => {
                let help = LitStr::new(&name_positions(&help.value()), help.span());

                quote!(::std::option::Option::Some(::std::format!(#help)))
            }
            None => quote!(::std::option::Option::None),
        };
        let details = self.marked("details", common)?;
        let other_infos = self.marked("other_infos", common)?;
        // A case that only exists with a feature, as `#[cfg(feature = "...")]`, keeps it.
        let cfgs = self
            .attributes
            .iter()
            .filter(|attribute| attribute.path().is_ident("cfg"));

        Ok(quote! {
            #(#cfgs)*
            #path #pattern => #common::__private::Description {
                status: #status,
                code: #code,
                help: #help,
                details: #details,
                other_infos: #other_infos,
            },
        })
    }

    /// Give a name to every field, so `help` can use them: `path`, or `_0` in a tuple.
    fn pattern(&self) -> TokenStream {
        let names = self.names();

        match self.fields {
            Fields::Named(_) => quote!({ #(#names),* }),
            Fields::Unnamed(_) => quote!((#(#names),*)),
            Fields::Unit => quote!(),
        }
    }

    fn names(&self) -> Vec<Ident> {
        let name = |(index, field): (usize, &syn::Field)| {
            field
                .ident
                .clone()
                .unwrap_or_else(|| format_ident!("_{index}"))
        };

        self.fields.iter().enumerate().map(name).collect()
    }

    /// Read the value of the field marked with `#[exception(<mark>)]`.
    fn marked(&self, mark: &str, common: &TokenStream) -> Result<TokenStream> {
        let mut found = quote!(::std::option::Option::None);

        for (field, name) in self.fields.iter().zip(self.names()) {
            for attribute in exception_attributes(&field.attrs) {
                attribute.parse_nested_meta(|meta| {
                    if !meta.path.is_ident("details") && !meta.path.is_ident("other_infos") {
                        return Err(meta.error("A field accepts `details` or `other_infos`."));
                    }

                    if meta.path.is_ident(mark) {
                        found = quote!(#common::__private::to_value(#name));
                    }

                    Ok(())
                })?;
            }
        }

        Ok(found)
    }
}

#[derive(Default)]
struct Options {
    status: Option<u16>,
    code: Option<String>,
    help: Option<LitStr>,
}

impl Options {
    fn from(attributes: &[Attribute]) -> Result<Self> {
        let mut options = Self::default();

        for attribute in exception_attributes(attributes) {
            attribute.parse_nested_meta(|meta| {
                if meta.path.is_ident("status") {
                    options.status = Some(status(&meta.value()?.parse()?)?);
                } else if meta.path.is_ident("code") {
                    options.code = Some(meta.value()?.parse::<LitStr>()?.value());
                } else if meta.path.is_ident("help") {
                    options.help = Some(meta.value()?.parse()?);
                } else {
                    let option = meta.path.to_token_stream();

                    return Err(meta.error(format!(
                        "Unknown option `{option}`. Use `status`, `code` or `help`."
                    )));
                }

                Ok(())
            })?;
        }

        Ok(options)
    }
}

fn exception_attributes(attributes: &[Attribute]) -> impl Iterator<Item = &Attribute> {
    attributes
        .iter()
        .filter(|attribute| attribute.path().is_ident("exception"))
}

fn status(number: &LitInt) -> Result<u16> {
    match number.base10_parse() {
        Ok(status @ 400..=599) => Ok(status),
        _ => Err(Error::new_spanned(
            number,
            "An error has a status from 400 to 599.",
        )),
    }
}

/// `BookingError` and `TimeTaken` become `E_BOOKING_TIME_TAKEN`.
fn default_code(names: &[&Ident]) -> String {
    let names = names.iter().map(|name| {
        let name = name.to_string();
        let short = name
            .strip_suffix("Error")
            .or(name.strip_suffix("Exception"));

        match short {
            Some(short) if !short.is_empty() => short.to_shouty_snake_case(),
            _ => name.to_shouty_snake_case(),
        }
    });

    format!("E_{}", names.collect::<Vec<_>>().join("_"))
}

/// Change `{0}` to `{_0}`, which is the name that a field of a tuple gets here.
fn name_positions(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut previous = ' ';
    let mut before_previous = ' ';

    for character in text.chars() {
        let is_position = previous == '{' && before_previous != '{' && character.is_ascii_digit();

        if is_position {
            result.push('_');
        }

        result.push(character);
        before_previous = previous;
        previous = character;
    }

    result
}

#[cfg(test)]
mod tests {
    use syn::{DeriveInput, parse_quote};

    use super::{default_code, derive, name_positions};

    fn error(input: DeriveInput) -> String {
        derive(input).unwrap_err().to_string()
    }

    #[test]
    fn says_what_is_wrong() {
        let errors = [
            (
                error(parse_quote!(
                    enum PayError {
                        #[exception(status = 200)]
                        Declined,
                    }
                )),
                "An error has a status from 400 to 599.",
            ),
            (
                error(parse_quote!(
                    enum PayError {
                        #[exception(message = "no")]
                        Declined,
                    }
                )),
                "Unknown option `message`. Use `status`, `code` or `help`.",
            ),
            (
                error(parse_quote!(
                    enum PayError {
                        Declined {
                            #[exception(info)]
                            id: u8,
                        },
                    }
                )),
                "A field accepts `details` or `other_infos`.",
            ),
            (
                error(parse_quote!(
                    struct PayError<T>(T);
                )),
                "`Exception` does not work with generic errors. Use a type without `<...>`.",
            ),
        ];

        for (found, expected) in errors {
            assert_eq!(found, expected);
        }
    }

    #[test]
    fn creates_the_code_from_the_names() {
        let codes = [
            (
                default_code(&[&parse_quote!(BookingError), &parse_quote!(TimeTaken)]),
                "E_BOOKING_TIME_TAKEN",
            ),
            (default_code(&[&parse_quote!(NoTimeException)]), "E_NO_TIME"),
            (
                default_code(&[&parse_quote!(PayError), &parse_quote!(Error)]),
                "E_PAY_ERROR",
            ),
        ];

        for (found, expected) in codes {
            assert_eq!(found, expected);
        }
    }

    #[test]
    fn gives_a_name_to_the_fields_of_a_tuple() {
        assert_eq!(
            name_positions("{0} and {1:?}, {{0}} and {name}"),
            "{_0} and {_1:?}, {{0}} and {name}"
        );
    }
}
