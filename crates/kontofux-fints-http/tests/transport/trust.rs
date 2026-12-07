//! The certificate check: always on, by the platform's verifier plus the
//! roots an application adds, or by the added roots alone (pinning); TLS
//! 1.2 or newer; a server without TLS is never talked to in plain text
//! ([PINTAN A]; [Formals I.4.1.1]; ARCHITECTURE §15.4).

use kontofux_fints::blocking::Transport;
use kontofux_fints::transport::{Delivery, Kind};
use kontofux_fints_http::HttpsTransport;
use rustls::ProtocolVersion;
use rustls::version::TLS12;

use crate::support::http::{self, contains};
use crate::support::{Authority, CONNECT_TIMEOUT, LOCAL, Server, TIMEOUT, client, failure, pinned, send};

#[test]
fn a_certificate_from_an_untrusted_authority_fails_the_handshake() {
    let (trusted, other) = (Authority::new("Trusted root"), Authority::new("Unknown root"));
    let server = Server::answering(other.server(&[LOCAL]), http::ok(b"never"));

    let (kind, delivery, _) = failure(send(&mut client(&server, &trusted)));

    assert_eq!((kind, delivery), (Kind::Tls, Delivery::NotSent));
    assert!(server.finish()[0].request.is_none(), "the request was sent");
}

#[test]
fn a_certificate_for_another_host_fails_the_handshake() {
    let authority = Authority::new("Trusted root");
    let server = Server::answering(authority.server(&["bank.invalid"]), http::ok(b"never"));

    let (kind, delivery, _) = failure(send(&mut client(&server, &authority)));

    assert_eq!((kind, delivery), (Kind::Tls, Delivery::NotSent));
}

#[test]
fn a_server_without_tls_gets_no_plain_text() {
    let server = Server::plain(http::ok(b"plain"));
    let mut transport = pinned(&server.url("/pintan"), &Authority::new("Trusted root")).build().unwrap();

    let (kind, delivery, _) = failure(send(&mut transport));

    assert_eq!((kind, delivery), (Kind::Tls, Delivery::NotSent));
    let raw = &server.finish()[0].raw;
    assert!(!contains(raw, b"POST") && !contains(raw, &http::base64(&http::client_message())[..16]));
}

#[test]
fn a_root_added_to_the_platform_store_is_trusted() {
    let authority = Authority::new("Added root");
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(&http::bank_message()));
    let mut transport = HttpsTransport::builder(&server.url("/pintan"))
        .root_certificate(authority.root())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .build()
        .unwrap();

    assert_eq!(send(&mut transport).unwrap(), http::bank_message());
}

#[test]
fn the_server_name_is_sent_for_a_host_name() {
    // `localhost` resolves without the network; the transport tries each
    // address it resolves to, so an IPv6 `::1` first does no harm.
    let authority = Authority::new("Trusted root");
    let server = Server::answering(authority.server(&["localhost"]), http::ok(b"ok"));
    let url = format!("https://localhost:{}/pintan", server.port());
    let mut transport = pinned(&url, &authority).build().unwrap();

    transport.round_trip(b"hello").unwrap();

    assert_eq!(server.finish()[0].server_name.as_deref(), Some("localhost"));
}

#[test]
fn tls_1_3_is_used_where_the_server_offers_it() {
    let authority = Authority::new("Trusted root");
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(b"ok"));

    client(&server, &authority).round_trip(b"hello").unwrap();

    assert_eq!(server.finish()[0].tls_version, Some(ProtocolVersion::TLSv1_3));
}

#[test]
fn tls_1_2_is_accepted_from_a_server_without_1_3() {
    let authority = Authority::new("Trusted root");
    let server = Server::answering(authority.server_with_versions(&[LOCAL], &[&TLS12]), http::ok(b"ok"));

    client(&server, &authority).round_trip(b"hello").unwrap();

    assert_eq!(server.finish()[0].tls_version, Some(ProtocolVersion::TLSv1_2));
}
