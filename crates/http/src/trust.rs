//! Who a request came from when proxies stand before the server, the hosts that the
//! application answers, and the id of each request.

use std::cell::RefCell;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use athenna_config::{App, Config};
use http::header::HOST;
use http::{HeaderMap, HeaderValue};

use crate::config::HttpConfig;
use crate::dispatch::Connection;

/// How the headers that a proxy writes begin.
const FORWARDED: &str = "x-forwarded-";

/// The longest id of a request that a trusted proxy may send.
const MAX_ID_LENGTH: usize = 128;

/// The text of a UUID. At the start of a word, where checking that it is text is faster.
#[derive(Clone)]
#[repr(align(8))]
pub(crate) struct Text([u8; 36]);

/// The id of a request.
#[derive(Clone)]
pub(crate) enum Id {
    /// A UUID, kept in its place, because every request has one.
    Own(Text),
    /// The one that a trusted proxy sent.
    Given(Arc<str>),
}

impl Id {
    pub(crate) fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Own(text) => &text.0,
            Self::Given(id) => id.as_bytes(),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            // A UUID is always text.
            Self::Own(text) => std::str::from_utf8(&text.0).unwrap_or_default(),
            Self::Given(id) => id,
        }
    }
}

/// The host and the port of a request, as `example.com:8080`.
pub(crate) enum Host {
    /// The header `Host`, without a copy of it. It was read as text before.
    Header(HeaderValue),
    Text(String),
}

impl Host {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Header(value) => value.to_str().unwrap_or_default(),
            Self::Text(text) => text,
        }
    }
}

/// What the server believes of a request, after its proxies.
pub(crate) struct Origin {
    /// The address of the client: the one of the connection, or the one that a trusted
    /// proxy saw.
    pub(crate) client: Option<IpAddr>,
    /// The request came with `https`, to the server or to a trusted proxy.
    pub(crate) secure: bool,
    pub(crate) host: Host,
    /// The id of the request.
    pub(crate) id: Id,
}

/// A network of `http.trusted_proxies`, as `10.0.0.0/8`, or one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Network {
    address: IpAddr,
    prefix: u8,
}

impl Network {
    /// Read `10.0.0.0/8`, `10.0.0.1`, `fd00::/8` or `::1`. Anything else is `None`.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix.parse::<u8>().ok()?)),
            None => (text, None),
        };
        let address = canonical(address.parse().ok()?);
        let bits = match address {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        let prefix = prefix.unwrap_or(bits);

        (prefix <= bits).then_some(Self { address, prefix })
    }

    /// Tell if an address is in the network.
    pub(crate) fn contains(&self, address: IpAddr) -> bool {
        match (self.address, canonical(address)) {
            (IpAddr::V4(network), IpAddr::V4(address)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);

                u32::from(network) & mask == u32::from(address) & mask
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);

                u128::from(network) & mask == u128::from(address) & mask
            }
            _ => false,
        }
    }
}

/// An IPv4 address written as IPv6, as `::ffff:10.0.0.1`, is the IPv4 one.
fn canonical(address: IpAddr) -> IpAddr {
    address.to_canonical()
}

/// The proxies of `http.trusted_proxies`, read once for each value of the list.
struct Proxies {
    source: Vec<String>,
    any: bool,
    networks: Vec<Network>,
}

static NONE: LazyLock<Arc<Proxies>> = LazyLock::new(|| {
    Arc::new(Proxies {
        source: Vec::new(),
        any: false,
        networks: Vec::new(),
    })
});

static PROXIES: Mutex<Option<Arc<Proxies>>> = Mutex::new(None);

fn proxies(list: &[String]) -> Arc<Proxies> {
    // Most applications have none, and a request of them takes no lock.
    if list.is_empty() {
        return Arc::clone(&NONE);
    }

    let mut cached = PROXIES.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some(proxies) = &*cached
        && proxies.source == list
    {
        return Arc::clone(proxies);
    }

    let proxies = Arc::new(Proxies {
        source: list.to_vec(),
        any: list.iter().any(|each| each.trim() == "*"),
        networks: list
            .iter()
            .filter_map(|each| Network::parse(each))
            .collect(),
    });

    *cached = Some(Arc::clone(&proxies));

    proxies
}

impl Proxies {
    fn trusts(&self, address: IpAddr) -> bool {
        self.networks
            .iter()
            .any(|network| network.contains(address))
    }
}

/// Read who a request came from. The `X-Forwarded-*` headers that are not believed are
/// removed, so no one reads them later.
pub(crate) fn resolve(
    config: &HttpConfig,
    headers: &mut HeaderMap,
    authority: Option<&str>,
    connection: Connection,
) -> Origin {
    let proxies = proxies(&config.trusted_proxies);
    let remote = connection.remote.map(|address| canonical(address.ip()));
    let trusted = remote.is_some_and(|address| proxies.any || proxies.trusts(address));
    let allowed: Vec<String> = if trusted {
        config
            .trusted_forwarded_headers
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect()
    } else {
        Vec::new()
    };
    // Only who comes through a proxy has them, and most names are not read again.
    let is_forwarded = headers
        .keys()
        .any(|name| name.as_str().starts_with(FORWARDED));
    let removed: Vec<String> = headers
        .keys()
        .filter(|_| is_forwarded)
        .map(http::HeaderName::as_str)
        .filter(|name| name.starts_with(FORWARDED) && !allowed.iter().any(|each| each == name))
        .map(ToString::to_string)
        .collect();

    for name in removed {
        headers.remove(name.as_str());
    }

    let client = if trusted && is_forwarded {
        client(headers, remote, &proxies)
    } else {
        remote
    };
    let secure = is_forwarded
        .then(|| first(headers, "x-forwarded-proto"))
        .flatten()
        .map_or(connection.secure, |proto| {
            proto.eq_ignore_ascii_case("https")
        });
    let host = is_forwarded
        .then(|| forwarded_host(headers))
        .flatten()
        .map(Host::Text)
        .or_else(|| {
            headers
                .get(HOST)
                .filter(|value| value.to_str().is_ok())
                .cloned()
                .map(Host::Header)
        })
        .or_else(|| authority.map(|host| Host::Text(host.to_string())))
        .unwrap_or_else(|| {
            Host::Text(
                connection
                    .local
                    .map_or_else(|| "localhost".to_string(), |local| local.to_string()),
            )
        });
    let request_id = &config.request_id;
    let id = (trusted && request_id.use_header)
        .then(|| headers.get(request_id.header.as_str()))
        .flatten()
        .and_then(|value| value.to_str().ok())
        .filter(|id| valid_id(id))
        .map_or_else(
            || {
                let mut text = Text([0; 36]);

                uuid::Uuid::new_v4().hyphenated().encode_lower(&mut text.0);

                Id::Own(text)
            },
            |id| Id::Given(id.into()),
        );

    Origin {
        client,
        secure,
        host,
        id,
    }
}

/// The client in `X-Forwarded-For`: from the right, the first address that is not of a
/// trusted proxy. With `*`, only the proxy that connected is skipped, so the client is the
/// last address that is not its own.
fn client(headers: &HeaderMap, remote: Option<IpAddr>, proxies: &Proxies) -> Option<IpAddr> {
    let chain: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|each| !each.is_empty())
        .collect();
    let mut client = remote;

    for each in chain.iter().rev() {
        let Some(address) = address(each) else {
            // A part that is not an address: nothing before it is believed.
            return client;
        };

        client = Some(address);

        let is_proxy = if proxies.any {
            Some(address) == remote
        } else {
            proxies.trusts(address)
        };

        if !is_proxy {
            return client;
        }
    }

    client
}

/// An address of `X-Forwarded-For`, as `203.0.113.7`, `203.0.113.7:4711`, `2001:db8::1`
/// or `[2001:db8::1]:4711`.
fn address(text: &str) -> Option<IpAddr> {
    if let Ok(address) = text.parse::<IpAddr>() {
        return Some(canonical(address));
    }

    if let Some(rest) = text.strip_prefix('[') {
        return rest
            .split_once(']')
            .and_then(|(address, _)| address.parse().ok())
            .map(canonical);
    }

    text.rsplit_once(':')
        .and_then(|(address, _)| address.parse().ok())
        .map(canonical)
}

/// The first value of a header that may have a list, as `https, http`.
fn first<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The host of `X-Forwarded-Host`, with the port of `X-Forwarded-Port`.
fn forwarded_host(headers: &HeaderMap) -> Option<String> {
    let host = first(headers, "x-forwarded-host")?;
    let port = first(headers, "x-forwarded-port").and_then(|port| port.parse::<u16>().ok());

    Some(match port {
        Some(port) => format!("{}:{port}", strip_port(host)),
        None => host.to_string(),
    })
}

/// `example.com` of `example.com:8080`, and `[::1]` of `[::1]:8080`.
pub(crate) fn strip_port(host: &str) -> &str {
    if host.starts_with('[') {
        return host.find(']').map_or(host, |end| &host[..=end]);
    }

    match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|char| char.is_ascii_digit()) => name,
        _ => host,
    }
}

/// An id that a proxy sent: 1 to 128 visible characters of ASCII, so it is safe in a log.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_graphic())
}

thread_local! {
    /// The last `APP_URL` and its host, so each request does not read the same URL again.
    static OWN: RefCell<(String, Option<String>)> = const { RefCell::new((String::new(), None)) };

    /// The last host that was allowed, with the version of the configuration that allowed it.
    /// Most requests ask for the same one.
    static LAST_ALLOWED: RefCell<Option<(u64, String)>> = const { RefCell::new(None) };
}

/// The longest host that is kept, as a name of DNS with a port.
const MAX_HOST: usize = 262;

/// Tell if the application answers a host, as `example.com`. Outside the environments
/// `local`, `development` and `test`, only the hosts of `http.trusted_hosts` are answered,
/// or, without it, the host of `APP_URL` and its subdomains.
///
/// `version` is the one of the configuration before `config` was read, so a change after it
/// makes the last answer old.
pub(crate) fn host_allowed(config: &HttpConfig, version: u64, host: &str) -> bool {
    LAST_ALLOWED.with_borrow_mut(|last| {
        if let Some((known, allowed)) = last
            && *known == version
            && allowed == host
        {
            return true;
        }

        let allowed = reads_allowed(config, host);

        if allowed && host.len() <= MAX_HOST {
            *last = Some((version, host.to_string()));
        }

        allowed
    })
}

/// Read the configuration to tell if the application answers a host.
fn reads_allowed(config: &HttpConfig, host: &str) -> bool {
    let app = Config::get::<App>();
    let environment = &app.environment;

    if environment.is_local() || environment.is_development() || environment.is_test() {
        return true;
    }

    let list = &config.trusted_hosts;
    let host = strip_port(host).trim_end_matches('.');

    if list.is_empty() {
        return OWN.with_borrow_mut(|own| {
            if own.0 != app.url {
                let host = url::Url::parse(&app.url)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_ascii_lowercase));

                *own = (app.url.clone(), host);
            }

            own.1
                .as_deref()
                .is_some_and(|own| is_own_host(host.as_bytes(), own.as_bytes()))
        });
    }

    let host = host.to_ascii_lowercase();

    list.iter().any(|pattern| host_matches(pattern, &host))
}

/// Whether a host is the one of the application, or a subdomain of it.
fn is_own_host(host: &[u8], own: &[u8]) -> bool {
    let Some(before) = host.len().checked_sub(own.len()) else {
        return false;
    };
    let (before, end) = host.split_at(before);

    end.eq_ignore_ascii_case(own) && (before.is_empty() || before.ends_with(b"."))
}

/// Tell if a host matches a pattern of `http.trusted_hosts`: `*` is any host,
/// `*.example.com` any subdomain of `example.com`, and anything else the host itself.
pub(crate) fn host_matches(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();

    if pattern == "*" {
        return true;
    }

    match pattern.strip_prefix("*.") {
        Some(domain) => host.ends_with(&format!(".{domain}")),
        None => host == pattern,
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Network, address, host_matches, strip_port, valid_id};

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_network_has_the_addresses_of_its_prefix() {
        let private = Network::parse("10.0.0.0/8").unwrap();

        assert!(private.contains(ip("10.1.2.3")));
        assert!(private.contains(ip("::ffff:10.1.2.3")));
        assert!(!private.contains(ip("11.0.0.1")));
        assert!(
            Network::parse("0.0.0.0/0")
                .unwrap()
                .contains(ip("203.0.113.7"))
        );
        assert!(Network::parse("10.0.0.1").unwrap().contains(ip("10.0.0.1")));
        assert!(!Network::parse("10.0.0.1").unwrap().contains(ip("10.0.0.2")));
        assert!(Network::parse("fd00::/8").unwrap().contains(ip("fd12::1")));
        assert!(!Network::parse("fd00::/8").unwrap().contains(ip("10.0.0.1")));
    }

    #[test]
    fn a_network_that_cannot_be_read_is_none() {
        for text in ["10.0.0/8", "10.0.0.0/33", "::/129", "*", "example.com", ""] {
            assert_eq!(Network::parse(text), None, "{text}");
        }
    }

    #[test]
    fn an_address_may_have_a_port() {
        assert_eq!(address("203.0.113.7:4711"), Some(ip("203.0.113.7")));
        assert_eq!(address("[2001:db8::1]:4711"), Some(ip("2001:db8::1")));
        assert_eq!(address("2001:db8::1"), Some(ip("2001:db8::1")));
        assert_eq!(address("unknown"), None);
    }

    #[test]
    fn a_host_pattern_takes_subdomains_only_with_its_star() {
        assert!(host_matches("example.com", "example.com"));
        assert!(!host_matches("example.com", "api.example.com"));
        assert!(host_matches("*.example.com", "api.example.com"));
        assert!(!host_matches("*.example.com", "example.com"));
        assert!(!host_matches("*.example.com", "badexample.com"));
        assert!(host_matches("*", "anything.test"));
    }

    #[test]
    fn the_port_leaves_the_host() {
        assert_eq!(strip_port("example.com:8080"), "example.com");
        assert_eq!(strip_port("[::1]:8080"), "[::1]");
        assert_eq!(strip_port("example.com"), "example.com");
    }

    #[test]
    fn an_id_is_short_and_visible() {
        assert!(valid_id("0f8e3c2a-1b2c-4d5e-8f90-123456789abc"));
        assert!(!valid_id(""));
        assert!(!valid_id("has space"));
        assert!(!valid_id("line\nbreak"));
        assert!(!valid_id(&"a".repeat(129)));
    }
}
