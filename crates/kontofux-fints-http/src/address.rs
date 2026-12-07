//! The bank's address: an `https` URL read into what a round trip needs.
//!
//! Deliberately narrower than RFC 3986: an address that a bank publishes for
//! its PIN/TAN access is `https://host[:port][/path][?query]`. User
//! information, fragments, non-ASCII host names and anything in the path or
//! query that is not visible ASCII are refused, so that nothing in the
//! address can change the request line or the `Host` field.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use rustls::pki_types::ServerName;

use crate::error::BuildError;

/// The port of `https`.
const HTTPS_PORT: u16 = 443;

/// The longest host name DNS allows [RFC 1035 §2.3.4].
const MAX_HOST_LEN: usize = 253;

/// Where and how to reach the bank.
#[derive(Debug, Clone)]
pub(crate) struct Address {
    /// What to resolve or connect to.
    pub(crate) host: Host,
    pub(crate) port: u16,
    /// The name the certificate must carry (and SNI, for a host name).
    pub(crate) server_name: ServerName<'static>,
    /// The value of the `Host` field: the host as written, with the port if
    /// the address names one.
    pub(crate) authority: String,
    /// The request target: path and query, at least `/`.
    pub(crate) target: String,
}

/// A host to connect to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Host {
    /// A name, resolved by the operating system for each round trip.
    Name(String),
    /// An address literal.
    Ip(IpAddr),
}

impl Address {
    /// Reads `url`.
    pub(crate) fn parse(url: &str) -> Result<Self, BuildError> {
        let (scheme, rest) = url.split_once("://").ok_or(BuildError::InvalidUrl)?;
        if !scheme.eq_ignore_ascii_case("https") {
            return Err(if is_scheme(scheme) { BuildError::NotHttps } else { BuildError::InvalidUrl });
        }
        if rest.contains('#') {
            return Err(BuildError::InvalidUrl);
        }
        let split = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at_checked(split).ok_or(BuildError::InvalidUrl)?;
        let target = request_target(target)?;
        let (host_text, port) = split_port(authority)?;
        let host = host(host_text)?;
        let server_name = match &host {
            Host::Ip(ip) => ServerName::IpAddress((*ip).into()),
            Host::Name(name) => ServerName::try_from(name.clone()).map_err(|_| BuildError::InvalidUrl)?,
        };
        Ok(Self { host, port: port.unwrap_or(HTTPS_PORT), server_name, authority: authority.to_owned(), target })
    }
}

/// RFC 3986 §3.1: a letter, then letters, digits, `+`, `-` and `.`.
fn is_scheme(scheme: &str) -> bool {
    let mut bytes = scheme.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

/// Path and query as the request line carries them: visible ASCII only.
fn request_target(target: &str) -> Result<String, BuildError> {
    if !target.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(BuildError::InvalidUrl);
    }
    Ok(if target.starts_with('/') { target.to_owned() } else { format!("/{target}") })
}

/// Splits `authority` into the host as written and the port, if any.
fn split_port(authority: &str) -> Result<(&str, Option<u16>), BuildError> {
    if authority.contains('@') {
        return Err(BuildError::InvalidUrl);
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']').ok_or(BuildError::InvalidUrl)?.saturating_add(1);
        let (host, rest) = authority.split_at_checked(end).ok_or(BuildError::InvalidUrl)?;
        if rest.is_empty() { (host, None) } else { (host, Some(rest.strip_prefix(':').ok_or(BuildError::InvalidUrl)?)) }
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    Ok((host, port.map(parse_port).transpose()?))
}

fn parse_port(port: &str) -> Result<u16, BuildError> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(BuildError::InvalidUrl);
    }
    port.parse::<u16>().ok().filter(|port| *port != 0).ok_or(BuildError::InvalidUrl)
}

fn host(text: &str) -> Result<Host, BuildError> {
    if let Some(literal) = text.strip_prefix('[').and_then(|text| text.strip_suffix(']')) {
        return literal.parse::<Ipv6Addr>().map(|ip| Host::Ip(ip.into())).map_err(|_| BuildError::InvalidUrl);
    }
    if let Ok(ip) = text.parse::<Ipv4Addr>() {
        return Ok(Host::Ip(ip.into()));
    }
    let valid = !text.is_empty()
        && text.len() <= MAX_HOST_LEN
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'));
    if valid { Ok(Host::Name(text.to_owned())) } else { Err(BuildError::InvalidUrl) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_address_is_read_into_its_parts() {
        let address = Address::parse("https://Fints.Bank.invalid:7000/a/b?c=d").unwrap();

        assert_eq!(address.host, Host::Name("Fints.Bank.invalid".to_owned()));
        assert_eq!((address.port, address.authority.as_str()), (7000, "Fints.Bank.invalid:7000"));
        assert_eq!(address.target, "/a/b?c=d");
    }

    #[test]
    fn the_default_port_and_path_are_filled_in_and_not_added_to_the_host_field() {
        let address = Address::parse("https://bank.invalid").unwrap();

        assert_eq!((address.port, address.authority.as_str(), address.target.as_str()), (443, "bank.invalid", "/"));
        assert_eq!(Address::parse("https://bank.invalid?x=1").unwrap().target, "/?x=1");
    }

    #[test]
    fn address_literals_are_not_server_names() {
        let v6 = Address::parse("https://[::1]:8443/").unwrap();
        assert_eq!(v6.host, Host::Ip(Ipv6Addr::LOCALHOST.into()));
        assert_eq!(v6.authority, "[::1]:8443");
        assert!(matches!(v6.server_name, ServerName::IpAddress(_)));
        assert_eq!(Address::parse("https://127.0.0.1/").unwrap().host, Host::Ip(Ipv4Addr::LOCALHOST.into()));
    }

    #[test]
    fn another_scheme_is_not_https_and_no_scheme_is_invalid() {
        assert!(matches!(Address::parse("http://bank.invalid/"), Err(BuildError::NotHttps)));
        assert!(matches!(Address::parse("wss://bank.invalid/"), Err(BuildError::NotHttps)));
        assert!(matches!(Address::parse("bank.invalid/x"), Err(BuildError::InvalidUrl)));
        assert!(matches!(Address::parse("1x://bank.invalid/"), Err(BuildError::InvalidUrl)));
    }

    #[test]
    fn nothing_in_the_address_can_change_the_request_line_or_host_field() {
        for url in [
            "https://bank.invalid/a b",
            "https://bank.invalid/a\r\nX-Injected: 1",
            "https://bank.invalid/ä",
            "https://bank.invalid\r\n/",
            "https://bank.invalid:443\r\n/",
            "https://[::1]x/",
            "https://[::1%eth0]/",
            "https://bank.invalid:/",
            "https://bank.invalid:+443/",
        ] {
            assert!(matches!(Address::parse(url), Err(BuildError::InvalidUrl)), "{url:?}");
        }
    }

    #[test]
    fn an_overlong_host_name_is_refused() {
        let url = format!("https://{}.invalid/", "a".repeat(MAX_HOST_LEN));
        assert!(matches!(Address::parse(&url), Err(BuildError::InvalidUrl)));
    }
}
