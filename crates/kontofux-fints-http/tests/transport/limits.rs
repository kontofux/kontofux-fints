//! Answers are bounded before they are decoded: the head by its own bound,
//! the body by the Base64 size of the largest message the access accepts
//! (`Builder::limits`; ARCHITECTURE §15.4: "response size capped before
//! base64 decoding").

use std::time::Duration;

use kontofux_fints::limits::Limits;
use kontofux_fints::transport::{Delivery, Kind};

use crate::support::http::{self, base64};
use crate::support::{Answer, Authority, LOCAL, Server, TIMEOUT, failure, pinned, send, timed};

/// The message bound of these tests.
const MAX_MESSAGE: usize = 3000;

/// One round trip with a message bound of [`MAX_MESSAGE`] against a server
/// that answers as `answer` says.
fn bounded(answer: Answer) -> Result<Vec<u8>, kontofux_fints::transport::Error> {
    bounded_within(answer, TIMEOUT)
}

/// [`bounded`] with the transport's total timeout `timeout`.
fn bounded_within(answer: Answer, timeout: Duration) -> Result<Vec<u8>, kontofux_fints::transport::Error> {
    let authority = Authority::new("Limit test root");
    let server = Server::tls(authority.server(&[LOCAL]), vec![answer]);
    let mut limits = Limits::default();
    limits = limits.with_max_message_len(MAX_MESSAGE);
    let mut transport = pinned(&server.url("/pintan"), &authority).limits(&limits).timeout(timeout).build().unwrap();
    send(&mut transport)
}

#[test]
fn a_message_at_the_bound_is_accepted() {
    let message = vec![b'x'; MAX_MESSAGE];

    assert_eq!(bounded(Answer::Send(http::ok(&message))).unwrap(), message);
}

#[test]
fn a_message_at_the_bound_with_line_breaks_is_accepted() {
    let message = vec![b'x'; MAX_MESSAGE];
    let answer = http::response(200, "OK", &[], &http::base64_with_line_breaks(&message));

    assert_eq!(bounded(Answer::Send(answer)).unwrap(), message);
}

#[test]
fn an_announced_length_beyond_the_bound_is_refused_without_waiting_for_the_body() {
    // The server announces 10 MB and then sends nothing: a transport that
    // read first and checked later would wait for the timeout.
    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 10000000\r\n\r\n".to_vec();

    // A long timeout, so that waiting for it and not waiting are far
    // apart, whatever the load on the machine running the test.
    let timeout = TIMEOUT * 4;
    let (result, elapsed) = timed(|| bounded_within(Answer::SendAndHold(head, timeout * 2), timeout));

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::TooLarge, Delivery::Unknown));
    assert!(elapsed < timeout / 2, "took {elapsed:?}");
}

#[test]
fn a_chunked_body_beyond_the_bound_is_refused() {
    let body = base64(&vec![b'x'; MAX_MESSAGE * 4]);

    let (kind, _, _) = failure(bounded(Answer::Send(http::chunked(&body, 512))));

    assert_eq!(kind, Kind::TooLarge);
}

#[test]
fn a_body_ended_by_closing_beyond_the_bound_is_refused() {
    let body = base64(&vec![b'x'; MAX_MESSAGE * 4]);

    let (kind, _, _) = failure(bounded(Answer::Send(http::close_delimited(&body))));

    assert_eq!(kind, Kind::TooLarge);
}

#[test]
fn a_body_that_decodes_beyond_the_bound_is_refused() {
    // Within the Base64 bound (no line breaks), one byte too many decoded.
    let answer = http::ok(&vec![b'x'; MAX_MESSAGE + 1]);

    let (kind, delivery, _) = failure(bounded(Answer::Send(answer)));

    assert_eq!((kind, delivery), (Kind::TooLarge, Delivery::Unknown));
}

#[test]
fn a_head_beyond_its_bound_is_refused() {
    let padding = format!("X-Padding: {}", "p".repeat(1000));
    let headers: Vec<&str> = std::iter::repeat_n(padding.as_str(), 200).collect();
    let answer = http::response(200, "OK", &headers, &base64(b"x"));

    let (kind, delivery, _) = failure(bounded(Answer::Send(answer)));

    assert_eq!((kind, delivery), (Kind::TooLarge, Delivery::Unknown));
}
