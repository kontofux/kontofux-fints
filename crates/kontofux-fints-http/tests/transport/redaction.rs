//! A request contains the PIN and an answer the user's banking data: neither
//! may appear in `Debug` of the transport or in any failure (crate
//! documentation, "Security properties"; `kontofux_fints::transport`,
//! "Contract for implementors").

use kontofux_fints::blocking::Transport;

use crate::support::http::{self, base64};
use crate::support::{Answer, Authority, LOCAL, Server, client, everything_said, exchange, failure, pinned};

/// What the answers of these tests carry where a bank would put the user's
/// data.
const SECRET_ANSWER: &[u8] = b"IBAN DE89370400440532013000 Erika Mustermann";

#[test]
fn debug_of_a_transport_shows_the_address_and_no_message() {
    let authority = Authority::new("Redaction test root");
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(SECRET_ANSWER));
    let mut transport = client(&server, &authority);
    transport.round_trip(&http::client_message()).unwrap();

    let debug = format!("{transport:?}");

    assert!(debug.contains(&server.url("/pintan")), "{debug}");
    assert!(!debug.contains("PIN12345") && !debug.contains("Mustermann"), "{debug}");
}

#[test]
fn debug_of_a_builder_counts_the_roots_instead_of_printing_them() {
    let builder = pinned("https://banking.invalid/", &Authority::new("Redaction test root"));

    let debug = format!("{builder:?}");

    assert!(debug.contains("roots: 1"), "{debug}");
}

#[test]
fn an_error_page_does_not_end_up_in_the_failure() {
    let page = [b"<html>".as_slice(), SECRET_ANSWER, b"</html>"].concat();
    let (result, _) =
        exchange(&Authority::new("Redaction test root"), vec![Answer::Send(http::response(500, "Error", &[], &page))]);

    let said = everything_said(&failure(result).2);

    assert!(!said.contains("Mustermann"), "{said}");
}

#[test]
fn a_body_that_cannot_be_decoded_does_not_end_up_in_the_failure() {
    let mut body = base64(SECRET_ANSWER);
    body.extend_from_slice(b"!!");
    let (result, _) =
        exchange(&Authority::new("Redaction test root"), vec![Answer::Send(http::response(200, "OK", &[], &body))]);

    let said = everything_said(&failure(result).2);

    assert!(
        !said.contains("Mustermann") && !said.contains(&String::from_utf8(base64(SECRET_ANSWER)).unwrap()[..20]),
        "{said}"
    );
}
