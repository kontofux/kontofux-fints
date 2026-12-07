//! Building a transport: which addresses are accepted, the options' checks
//! and defaults, and that building opens no connection.

use std::net::TcpListener;
use std::time::Duration;

use kontofux_fints::limits::Limits;
use kontofux_fints_http::{BuildError, Builder, HttpsTransport};

use crate::support::{Authority, pinned};

/// Builds with a pinned root, so that no test depends on the machine's
/// trust store.
fn build(url: &str) -> Result<HttpsTransport, BuildError> {
    pinned(url, &Authority::new("Build test root")).build()
}

#[test]
fn only_https_is_accepted() {
    // PIN/TAN requires TLS on the transport level [PINTAN A], [Formals
    // I.4.1.1]: a plain-text address is refused before anything happens.
    for url in ["http://fints.beispielbank.invalid/pintan", "ftp://fints.beispielbank.invalid/", "fints.invalid/x"] {
        let error = build(url).unwrap_err();
        assert!(matches!(error, BuildError::NotHttps | BuildError::InvalidUrl), "{url}: {error:?}");
    }
    assert!(matches!(build("http://127.0.0.1:8080/").unwrap_err(), BuildError::NotHttps));
}

#[test]
fn the_addresses_banks_publish_are_accepted() {
    for url in [
        "https://fints.beispielbank.invalid/pintan",
        "https://hbci.sparkasse-nirgendwo.invalid/",
        "https://banking.invalid:7000/PinTanServlet",
        "HTTPS://banking.invalid/upper-case-scheme",
        "https://127.0.0.1:8443/fints?bank=1",
        "https://[::1]:8443/",
        "https://banking.invalid",
    ] {
        let transport = build(url).unwrap_or_else(|error| panic!("{url}: {error:?}"));
        assert_eq!(transport.url(), url);
    }
}

#[test]
fn malformed_addresses_are_refused() {
    for url in [
        "https://",
        "https:///pintan",
        "https://user:secret@banking.invalid/",
        "https://banking.invalid/pintan#fragment",
        "https://bänk.invalid/",
        "https://banking.invalid:0/",
        "https://banking.invalid:65536/",
        "https://banking.invalid:port/",
        "https://banking invalid/",
        "https://[::1/",
    ] {
        assert!(matches!(build(url), Err(BuildError::InvalidUrl)), "{url}: {:?}", build(url));
    }
}

#[test]
fn a_user_agent_that_could_add_a_header_is_refused() {
    let root = Authority::new("Build test root");
    for agent in ["app\r\nCookie: session=1", "app\n", "app\u{7f}", "äpp"] {
        let result = pinned("https://banking.invalid/", &root).user_agent(agent).build();
        assert!(matches!(result, Err(BuildError::InvalidUserAgent)), "{agent:?}: {result:?}");
    }
    assert!(pinned("https://banking.invalid/", &root).user_agent("Example Finance/2.1 (Linux)").build().is_ok());
}

#[test]
fn zero_timeouts_are_refused() {
    let root = Authority::new("Build test root");
    let connect = pinned("https://banking.invalid/", &root).connect_timeout(Duration::ZERO).build();
    assert!(matches!(connect, Err(BuildError::InvalidTimeout)), "{connect:?}");
    let total = pinned("https://banking.invalid/", &root).timeout(Duration::ZERO).build();
    assert!(matches!(total, Err(BuildError::InvalidTimeout)), "{total:?}");
}

#[test]
fn a_root_that_is_not_a_certificate_is_refused() {
    let root = Authority::new("Build test root");
    let result = pinned("https://banking.invalid/", &root).root_certificate(b"not a certificate".to_vec()).build();
    assert!(matches!(result, Err(BuildError::InvalidCertificate { index: 1 })), "{result:?}");
}

#[test]
fn without_the_platform_store_a_root_is_needed() {
    let result = HttpsTransport::builder("https://banking.invalid/").without_platform_roots().build();
    assert!(matches!(result, Err(BuildError::NoRoots)), "{result:?}");
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let transport = build("https://banking.invalid/").unwrap();
    let defaults = HttpsTransport::builder("https://banking.invalid/")
        .without_platform_roots()
        .root_certificate(Authority::new("Build test root").root())
        .build()
        .unwrap();
    assert_eq!(defaults.connect_timeout(), Builder::DEFAULT_CONNECT_TIMEOUT);
    assert_eq!(defaults.timeout(), Builder::DEFAULT_TIMEOUT);
    assert_eq!(defaults.max_message_len(), Limits::default().max_message_len());
    assert_eq!(Builder::DEFAULT_USER_AGENT, "kontofux-fints-http");
    // The tests' own values are taken.
    assert_eq!(transport.timeout(), crate::support::TIMEOUT);
}

#[test]
fn the_message_bound_comes_from_the_access_limits() {
    let mut limits = Limits::default();
    limits = limits.with_max_message_len(4096);
    let transport = pinned("https://banking.invalid/", &Authority::new("Build test root")).limits(&limits).build();
    assert_eq!(transport.unwrap().max_message_len(), 4096);
}

#[test]
fn building_opens_no_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://127.0.0.1:{}/pintan", listener.local_addr().unwrap().port());

    let transport = build(&url);

    assert!(transport.is_ok(), "{transport:?}");
    listener.set_nonblocking(true).unwrap();
    assert!(listener.accept().is_err(), "the builder connected");
}
