//! The answers banks give and the transport understands: Base64 with or
//! without line breaks, a body with a length, in chunks or ended by closing
//! the connection, after an informational answer (RFC 9112 §6; crate
//! documentation, "What goes over the wire").

use crate::support::http::{self, base64, base64_with_line_breaks};
use crate::support::{Answer, Authority, exchange};

/// The message a server answering with `bytes` delivers to the client.
fn delivered(bytes: Vec<u8>) -> Vec<u8> {
    let (result, _) = exchange(&Authority::new("Response test root"), vec![Answer::Send(bytes)]);
    result.unwrap()
}

#[test]
fn an_answer_with_a_length_is_decoded() {
    assert_eq!(delivered(http::ok(&http::bank_message())), http::bank_message());
}

#[test]
fn line_breaks_in_the_base64_body_are_tolerated() {
    let body = base64_with_line_breaks(&http::client_message());
    let answer = http::response(200, "OK", &[], &body);

    assert_eq!(delivered(answer), http::client_message());
}

#[test]
fn a_chunked_answer_is_joined() {
    let answer = http::chunked(&base64(&http::client_message()), 100);

    assert_eq!(delivered(answer), http::client_message());
}

#[test]
fn an_answer_ended_by_closing_the_connection_is_complete_at_the_close() {
    let answer = http::close_delimited(&base64(&http::bank_message()));

    assert_eq!(delivered(answer), http::bank_message());
}

/// Some bank front ends close the connection without TLS' `close_notify`
/// (AqBanking tolerates it for every bank). Where the body's end is known
/// from its framing, nothing of it can be missing.
#[test]
fn an_answer_with_a_known_length_is_complete_without_close_notify() {
    let message = http::bank_message();
    for answer in [http::ok(&message), http::chunked(&base64(&message), 100)] {
        let (result, _) = exchange(&Authority::new("Response test root"), vec![Answer::SendAndDrop(answer)]);
        assert_eq!(result.unwrap(), message);
    }
}

#[test]
fn an_informational_answer_before_the_answer_is_skipped() {
    let mut answer = b"HTTP/1.1 100 Continue\r\n\r\n".to_vec();
    answer.extend_from_slice(&http::ok(&http::bank_message()));

    assert_eq!(delivered(answer), http::bank_message());
}

#[test]
fn header_names_are_case_insensitive() {
    let body = base64(&http::bank_message());
    let mut answer = format!("HTTP/1.1 200 OK\r\ncontent-LENGTH: {}\r\n\r\n", body.len()).into_bytes();
    answer.extend_from_slice(&body);

    assert_eq!(delivered(answer), http::bank_message());
}

#[test]
fn an_http_1_0_answer_is_understood() {
    let body = base64(&http::bank_message());
    let mut answer = format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
    answer.extend_from_slice(&body);

    assert_eq!(delivered(answer), http::bank_message());
}
