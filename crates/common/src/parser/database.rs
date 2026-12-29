use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use serde_json::{Map, Value};

use crate::{CommonError, Parser, Secret};

/// What must be encoded in the user and the password of an address.
const USER_INFO: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b':')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// The parts of a database URL, such as `postgresql://user:password@host:5432/app`.
///
/// The password is a [`Secret`], so it never appears in a log.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// # fn main() -> Result<()> {
/// let connection = Parser::db_url_to_connection_obj("postgresql://app:p%40ss@127.0.0.1:5432/app")?;
///
/// assert_eq!(connection.password.as_ref().map(|password| password.expose().as_str()), Some("p@ss"));
/// assert_eq!(format!("{connection:?}").contains("p@ss"), false);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct ConnectionObject {
    /// Such as `postgresql` or `mysql`.
    pub protocol: String,
    /// The user, already decoded.
    pub user: Option<String>,
    /// The password, already decoded.
    pub password: Option<Secret<String>>,
    /// The hosts. A cluster has more than one, each with its own port.
    pub hosts: Vec<String>,
    /// The port of a single host.
    pub port: Option<u16>,
    /// The name of the database, already decoded. It may be empty, as in
    /// `redis://localhost:6379`.
    pub database: String,
    /// The options after the `?`.
    pub options: Map<String, Value>,
}

impl Parser {
    /// Read a database URL.
    ///
    /// The user and the password are decoded, so `p%40ss` is `p@ss`. The database may be
    /// left out, as in `redis://localhost:6379`.
    ///
    /// # Errors
    ///
    /// Fails when the URL has no protocol, no host or an invalid port. The URL is not in
    /// the error, because it may have a password.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let connection = Parser::db_url_to_connection_obj("postgresql://127.0.0.1:5432/app?ssl=true")?;
    ///
    /// assert_eq!(connection.hosts, ["127.0.0.1"]);
    /// assert_eq!(connection.port, Some(5432));
    /// assert_eq!(connection.options["ssl"], "true");
    /// # Ok(())
    /// # }
    /// ```
    pub fn db_url_to_connection_obj(url: &str) -> Result<ConnectionObject, CommonError> {
        read_url(url).ok_or(CommonError::InvalidDatabaseUrl)
    }

    /// Write a database URL. The user, the password and the database are encoded.
    ///
    /// A password without a user is written as `redis://:password@host`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let connection = ConnectionObject {
    ///     protocol: "postgresql".to_string(),
    ///     user: Some("app".to_string()),
    ///     password: Some(Secret::from("p@ss")),
    ///     hosts: vec!["127.0.0.1".to_string()],
    ///     port: Some(5432),
    ///     database: "app".to_string(),
    ///     ..Default::default()
    /// };
    ///
    /// assert_eq!(Parser::connection_obj_to_db_url(&connection), "postgresql://app:p%40ss@127.0.0.1:5432/app");
    /// ```
    pub fn connection_obj_to_db_url(connection: &ConnectionObject) -> String {
        let mut url = format!("{}://", connection.protocol);

        if connection.user.is_some() || connection.password.is_some() {
            if let Some(user) = &connection.user {
                url.push_str(&utf8_percent_encode(user, USER_INFO).to_string());
            }

            if let Some(password) = &connection.password {
                url.push(':');
                url.push_str(&utf8_percent_encode(password.expose(), USER_INFO).to_string());
            }

            url.push('@');
        }

        url.push_str(&connection.hosts.join(","));

        if let (Some(port), [_]) = (connection.port, connection.hosts.as_slice()) {
            url.push_str(&format!(":{port}"));
        }

        if !connection.database.is_empty() || !connection.options.is_empty() {
            url.push('/');
            url.push_str(&utf8_percent_encode(&connection.database, USER_INFO).to_string());
        }

        if !connection.options.is_empty() {
            url.push('?');
            url.push_str(&Self::json_to_form_data(&Value::Object(
                connection.options.clone(),
            )));
        }

        url
    }
}

fn read_url(url: &str) -> Option<ConnectionObject> {
    let (protocol, rest) = url.trim().split_once("://")?;
    // The credentials end at the last `@` before the options, so a password may have `@`
    // and `/`, and an email in the options is not taken as a user.
    let before_options = rest.split_once('?').map_or(rest, |(before, _)| before);
    let (credentials, rest) = match before_options.rfind('@') {
        Some(at) => (Some(&rest[..at]), &rest[at + 1..]),
        None => (None, rest),
    };
    let (hosts, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let path = path.strip_prefix('/').unwrap_or(path);
    let (database, options) = path.split_once('?').unwrap_or((path, ""));
    let is_name = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
    };

    if !is_name(protocol) || hosts.is_empty() {
        return None;
    }

    let mut connection = ConnectionObject {
        protocol: protocol.to_string(),
        database: decode(database)?,
        options: Parser::form_data_to_json(options)
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ..ConnectionObject::default()
    };

    if let Some(credentials) = credentials {
        let (user, password) = match credentials.split_once(':') {
            Some((user, password)) => (user, Some(password)),
            None => (credentials, None),
        };

        connection.user = Some(decode(user)?).filter(|user| !user.is_empty());
        connection.password = match password {
            Some(password) => Some(Secret::new(decode(password)?)),
            None => None,
        };
    }

    if hosts.contains(',') {
        connection.hosts = hosts.split(',').map(str::to_string).collect();

        return Some(connection);
    }

    // `[::1]:5432` is an IPv6 address with a port.
    let port_start = match hosts.rfind(']') {
        Some(end) => hosts[end..].find(':').map(|position| end + position),
        None => hosts.rfind(':'),
    };

    match port_start {
        Some(position) => {
            connection.hosts = vec![hosts[..position].to_string()];
            connection.port = Some(hosts[position + 1..].parse().ok()?);
        }
        None => connection.hosts = vec![hosts.to_string()],
    }

    Some(connection)
}

fn decode(text: &str) -> Option<String> {
    percent_decode_str(text)
        .decode_utf8()
        .ok()
        .map(|text| text.into_owned())
}
