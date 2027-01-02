//! The code inside a macro, as `self.total()` in `json!({ "total": self.total() })`.

use proc_macro2::{Spacing, TokenStream, TokenTree};

/// The expressions between the commas, the `:` and the `=>` of a macro, also inside brackets.
pub(super) fn expressions(tokens: TokenStream) -> Vec<syn::Expr> {
    let mut found = Vec::new();

    for part in parts(tokens) {
        if let Ok(expr) = syn::parse2(part.clone()) {
            found.push(expr);
            continue;
        }

        // `message = socket.receive() => { ... }`, of `select!`.
        let tokens: Vec<TokenTree> = part.into_iter().collect();
        let pieces: Vec<&[TokenTree]> = tokens.split(is_sign).collect();

        for piece in &pieces {
            let expr = syn::parse2(piece.iter().cloned().collect());

            match expr {
                Ok(expr) if pieces.len() > 1 => found.push(expr),
                _ => found.extend(inside(piece)),
            }
        }
    }

    found
}

fn is_sign(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Punct(sign) if ['=', '>'].contains(&sign.as_char()))
}

fn inside(tokens: &[TokenTree]) -> Vec<syn::Expr> {
    let groups = tokens.iter().filter_map(|token| match token {
        TokenTree::Group(group) => Some(group.stream()),
        _ => None,
    });

    groups.flat_map(expressions).collect()
}

fn parts(tokens: TokenStream) -> Vec<TokenStream> {
    let mut parts = vec![TokenStream::new()];
    // `::` is part of a path, and ends nothing.
    let mut joint = false;

    for token in tokens {
        let is_end = match &token {
            TokenTree::Punct(sign) if sign.as_char() == ':' => {
                let is_first = sign.spacing() == Spacing::Joint;
                let is_end = !joint && !is_first;

                joint = is_first;
                is_end
            }
            TokenTree::Punct(sign) => [',', ';'].contains(&sign.as_char()),
            _ => false,
        };

        if is_end {
            parts.push(TokenStream::new());
        } else if let Some(part) = parts.last_mut() {
            part.extend([token]);
        }
    }

    parts
}
