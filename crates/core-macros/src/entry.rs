use proc_macro2::TokenStream;
use quote::quote;
use syn::meta::ParseNestedMeta;
use syn::{ItemFn, LitStr, ReturnType};

use crate::{krate, library};

/// What `#[athenna::main(..)]` receives.
#[derive(Default)]
struct Options {
    /// `env_path = "config/.env"`: the `.env` file to read instead of the one of `APP_ENV`.
    env_path: Option<LitStr>,
}

impl Options {
    fn parse(&mut self, meta: &ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("env_path") {
            let path: LitStr = meta.value()?.parse()?;

            if path.value().trim().is_empty() {
                return Err(syn::Error::new_spanned(&path, "`env_path` is empty"));
            }

            self.env_path = Some(path);

            return Ok(());
        }

        Err(meta.error("`#[athenna::main]` only takes `env_path = \"..\"`"))
    }
}

/// Write the real `main`: it prepares the process, starts the runtime and runs the
/// `async fn main` of the project inside it.
pub(crate) fn expand(attribute: TokenStream, item: ItemFn) -> syn::Result<TokenStream> {
    let mut options = Options::default();

    if !attribute.is_empty() {
        let parser = syn::meta::parser(|meta| options.parse(&meta));

        syn::parse::Parser::parse2(parser, attribute)?;
    }

    if item.sig.asyncness.is_none() {
        return Err(syn::Error::new_spanned(
            item.sig.fn_token,
            "`#[athenna::main]` goes on `async fn main() -> Result<()>`",
        ));
    }

    if !item.sig.inputs.is_empty() || !item.sig.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.sig.inputs,
            "`main` takes no arguments: read them with `Ignite::new().console()`",
        ));
    }

    let core = krate::core();
    let keep = library::keep();
    let attributes = &item.attrs;
    let visibility = &item.vis;
    let name = &item.sig.ident;
    let body = &item.block;
    let env_path = match &options.env_path {
        Some(path) => quote!(::core::option::Option::Some(#path)),
        None => quote!(::core::option::Option::None),
    };
    let output = match &item.sig.output {
        ReturnType::Default => quote!(()),
        ReturnType::Type(_, ty) => quote!(#ty),
    };

    Ok(quote! {
        #(#attributes)*
        #visibility fn #name() -> ::std::process::ExitCode {
            #keep

            async fn application() -> #output #body

            #core::__private::main(
                #core::__private::Package {
                    name: ::core::env!("CARGO_PKG_NAME"),
                    version: ::core::env!("CARGO_PKG_VERSION"),
                    env_path: #env_path,
                },
                application,
            )
        }
    })
}
