//! The request a bank receives: one HTTPS POST per message, the message in
//! Base64 without line breaks, and exactly the documented header fields
//! ([Formals] data dictionary "Filterfunktion" `MIM`; RESEARCH R 12; crate
//! documentation, "What goes over the wire").

use kontofux_fints::blocking::Transport;
use kontofux_fints_http::CONTENT_TYPE;

use crate::support::http::{self, base64};
use crate::support::{Authority, LOCAL, Server, client, pinned};

/// The request the server received for one round trip with the client
/// message, the transport built from `configure`.
fn received(
    path: &str,
    configure: impl FnOnce(&str, &Authority) -> kontofux_fints_http::Builder,
) -> crate::support::server::Request {
    let authority = Authority::new("Request test root");
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(&http::bank_message()));
    let mut transport = configure(&server.url(path), &authority).build().unwrap();
    transport.round_trip(&http::client_message()).unwrap();
    server.request()
}

fn default_request() -> crate::support::server::Request {
    received("/pintan", pinned)
}

#[test]
fn the_message_is_the_body_in_base64_without_line_breaks() {
    let request = default_request();

    assert_eq!(request.body, base64(&http::client_message()));
    assert!(!request.body.contains(&b'\n') && !request.body.contains(&b'\r'));
}

#[test]
fn the_content_length_is_that_of_the_encoded_body() {
    let request = default_request();

    assert_eq!(request.header("Content-Length"), Some(request.body.len().to_string().as_str()));
}

#[test]
fn the_request_is_a_post_to_the_path_and_query_of_the_address() {
    assert_eq!(received("/fints/pintan?bank=1", pinned).line, "POST /fints/pintan?bank=1 HTTP/1.1");
    assert_eq!(received("", pinned).line, "POST / HTTP/1.1");
}

#[test]
fn the_header_fields_are_exactly_the_documented_ones() {
    let request = default_request();

    // Nothing implicit: no cookies, no compression, no expectations, no
    // credentials of any kind in the HTTP layer.
    assert_eq!(request.header_names(), ["connection", "content-length", "content-type", "host", "user-agent"]);
    assert_eq!(request.header("Content-Type"), Some(CONTENT_TYPE));
    assert_eq!(request.header("Connection"), Some("close"));
}

#[test]
fn the_host_field_names_host_and_port() {
    let authority = Authority::new("Request test root");
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(&http::bank_message()));
    let mut transport = client(&server, &authority);
    transport.round_trip(&http::client_message()).unwrap();
    let port = server.port();

    assert_eq!(server.request().header("Host"), Some(format!("127.0.0.1:{port}").as_str()));
}

#[test]
fn the_user_agent_is_neutral_unless_the_application_sets_one() {
    assert_eq!(default_request().header("User-Agent"), Some("kontofux-fints-http"));
    let own = received("/pintan", |url, authority| pinned(url, authority).user_agent("Example Finance/2.1"));
    assert_eq!(own.header("User-Agent"), Some("Example Finance/2.1"));
}

#[test]
fn every_message_goes_over_a_connection_of_its_own() {
    let authority = Authority::new("Request test root");
    let answers =
        vec![crate::support::Answer::Send(http::ok(b"first")), crate::support::Answer::Send(http::ok(b"second"))];
    let server = Server::tls(authority.server(&[LOCAL]), answers);
    let mut transport = client(&server, &authority);

    let first = transport.round_trip(b"one").unwrap();
    let second = transport.round_trip(b"two").unwrap();

    assert_eq!((first.as_slice(), second.as_slice()), (b"first".as_slice(), b"second".as_slice()));
    let seen = server.finish();
    let bodies: Vec<_> = seen.iter().map(|seen| seen.request.as_ref().unwrap().body.clone()).collect();
    assert_eq!(bodies, [base64(b"one"), base64(b"two")]);
}
