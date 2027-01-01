//! Keys and passwords in the code, found without an AI: it is free, and never forgets.

/// The characters that follow the start of a key. A name of the code, as `npm_package_name`,
/// has others.
#[derive(Clone, Copy)]
enum Body {
    /// Capital letters and digits.
    Capitals,
    /// Letters and digits.
    Plain,
    /// Letters, digits, `_`, `-` and `.`.
    Any,
}

/// How the keys of the most used services start, the fewest characters that follow, and which.
const KEYS: [(&str, usize, Body); 18] = [
    ("AKIA", 16, Body::Capitals),
    ("ASIA", 16, Body::Capitals),
    ("AIza", 30, Body::Any),
    ("ghp_", 30, Body::Plain),
    ("gho_", 30, Body::Plain),
    ("ghs_", 30, Body::Plain),
    ("github_pat_", 30, Body::Any),
    ("glpat-", 18, Body::Any),
    ("npm_", 30, Body::Plain),
    ("sk_live_", 16, Body::Plain),
    ("rk_live_", 16, Body::Plain),
    ("whsec_", 20, Body::Plain),
    ("sk-ant-", 20, Body::Any),
    ("sk-proj-", 20, Body::Any),
    ("xoxb-", 20, Body::Any),
    ("xoxp-", 20, Body::Any),
    ("SG.", 40, Body::Any),
    ("cio", 32, Body::Plain),
];
const HIDDEN: &str = "[a secret was hidden here]";

/// The line without its secrets, or nothing when it has none.
pub(super) fn hide(line: &str) -> Option<String> {
    if line.contains("-----BEGIN") && line.contains("PRIVATE KEY") {
        return Some(HIDDEN.to_string());
    }

    let mut hidden = line.to_string();

    for word in line.split(|char: char| !is_part_of_key(char)) {
        let word = word.trim_end_matches('.');

        if is_key(word) {
            hidden = hidden.replace(word, HIDDEN);
        }
    }

    if let Some(password) = password_of_url(line) {
        hidden = hidden.replace(&format!(":{password}@"), &format!(":{HIDDEN}@"));
    }

    (hidden != line).then_some(hidden)
}

fn is_part_of_key(char: char) -> bool {
    char.is_ascii_alphanumeric() || matches!(char, '_' | '-' | '.')
}

fn is_key(word: &str) -> bool {
    KEYS.iter().any(|(start, size, body)| {
        word.strip_prefix(start).is_some_and(|rest| {
            // A real key is random, so one of this size without a digit is a name or an example.
            rest.len() >= *size
                && rest.chars().any(|char| char.is_ascii_digit())
                && rest.chars().all(|char| match body {
                    Body::Capitals => char.is_ascii_uppercase() || char.is_ascii_digit(),
                    Body::Plain => char.is_ascii_alphanumeric(),
                    Body::Any => true,
                })
        })
    })
}

/// The password of `postgres://user:password@host`, unless the host is this computer or an
/// example.
fn password_of_url(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("://")?;
    let end = rest
        .find(|char: char| char.is_whitespace() || matches!(char, '/' | '"' | '\'' | '`'))
        .unwrap_or(rest.len());
    let (user, host) = rest[..end].rsplit_once('@')?;
    let (_, password) = user.split_once(':')?;
    let is_local = ["localhost", "127.0.0.1", "0.0.0.0", "example."]
        .iter()
        .any(|name| host.contains(name));
    // `${PASSWORD}`, `{password}` and `<password>` are places for one.
    let is_place = password.is_empty() || password.contains(['$', '{', '<', '*']);

    (!is_local && !is_place).then_some(password)
}
