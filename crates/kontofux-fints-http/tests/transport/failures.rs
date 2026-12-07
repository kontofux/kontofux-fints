//! Every failure with its `Kind` and `Delivery`: `NotSent` only when no
//! byte of the request can have reached the server, `Unknown` otherwise
//! (ARCHITECTURE §12.1; crate documentation, "What the driver learns from a
//! failure").

use std::time::Duration;

use kontofux_fints::blocking::Transport;
use kontofux_fints::transport::{Delivery, Kind};

use crate::support::http::{self, base64};
use crate::support::server::closed_port;
use crate::support::{
    Answer, Authority, CONNECT_TIMEOUT, LOCAL, Server, TIMEOUT, exchange, failure, pinned, send, timed,
};

fn authority() -> Authority {
    Authority::new("Failure test root")
}

#[test]
fn a_status_other_than_2xx_is_reported_with_its_code() {
    for status in [400, 404, 500, 503] {
        let answer = http::response(status, "Error", &[], b"<html>error</html>");

        let (result, seen) = exchange(&authority(), vec![Answer::Send(answer)]);

        let (kind, delivery, _) = failure(result);
        assert_eq!((kind, delivery), (Kind::Status(status), Delivery::Unknown), "{status}");
        assert!(seen.request.is_some(), "the server received the request");
    }
}

#[test]
fn a_redirect_is_reported_and_not_followed() {
    let authority = authority();
    // The address the redirect points to: a server that records whether
    // anybody came.
    let elsewhere = Server::answering(authority.server(&[LOCAL]), http::ok(b"elsewhere"));
    let location = format!("Location: {}", elsewhere.url("/pintan"));
    let redirect = http::response(302, "Found", &[location.as_str()], b"");

    let (result, _) = exchange(&authority, vec![Answer::Send(redirect)]);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Status(302), Delivery::Unknown));
    // The client call has returned: whoever follows the redirect has done so.
    assert!(elsewhere.finish_now().is_empty(), "the redirect was followed");
}

/// Longer than any system takes to report a refused connection. Linux and
/// macOS refuse at once; Windows first repeats the attempt for a second or
/// two, and a timeout that expires meanwhile is rightly [`Kind::Timeout`].
const REFUSAL_WINDOW: Duration = Duration::from_secs(20);

#[test]
fn a_refused_connection_is_connect_and_not_sent() {
    let url = format!("https://127.0.0.1:{}/pintan", closed_port());
    // Both timeouts bound the attempt: neither may end it before the refusal.
    let mut transport =
        pinned(&url, &authority()).connect_timeout(REFUSAL_WINDOW).timeout(REFUSAL_WINDOW).build().unwrap();

    let (kind, delivery, _) = failure(send(&mut transport));

    assert_eq!((kind, delivery), (Kind::Connect, Delivery::NotSent));
}

#[test]
fn a_handshake_that_never_completes_times_out_before_anything_is_sent() {
    // Silent far longer than the bound below, so that only the transport's
    // own timeouts can end the call within it.
    let server = Server::silent(TIMEOUT * 4);
    let mut transport = pinned(&server.url("/pintan"), &authority()).build().unwrap();

    let (result, elapsed) = timed(|| send(&mut transport));

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Timeout, Delivery::NotSent));
    assert!(elapsed < CONNECT_TIMEOUT + TIMEOUT * 2, "took {elapsed:?}");
    assert!(!http::contains(&server.finish()[0].raw, b"POST"), "nothing of the request was sent");
}

#[test]
fn a_bank_that_never_answers_times_out_after_sending() {
    // Only the round trip is timed: the server holds the connection far
    // longer, and waiting for it to finish would time the server.
    let (result, elapsed) = timed_round_trip(Answer::SendAndHold(Vec::new(), TIMEOUT * 8));

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Timeout, Delivery::Unknown));
    assert!(elapsed < TIMEOUT * 4, "took {elapsed:?}");
}

/// One round trip against a server that answers as `answer` says, and how
/// long it took; the server is not waited for.
fn timed_round_trip(answer: Answer) -> (Result<Vec<u8>, kontofux_fints::transport::Error>, Duration) {
    let authority = authority();
    let server = Server::tls(authority.server(&[LOCAL]), vec![answer]);
    let mut transport = crate::support::client(&server, &authority);
    timed(|| send(&mut transport))
}

#[test]
fn the_total_timeout_bounds_an_answer_that_trickles_in() {
    // Every single read succeeds in time; only a deadline for the whole
    // round trip stops this.
    let answer = http::ok(&vec![b'A'; 600]);
    let trickle = Answer::Dribble(answer, Duration::from_millis(20));

    let (result, elapsed) = timed_round_trip(trickle);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Timeout, Delivery::Unknown));
    assert!(elapsed < TIMEOUT * 3, "took {elapsed:?}");
}

#[test]
fn a_connection_closed_without_an_answer_is_io_and_unknown() {
    let (result, seen) = exchange(&authority(), vec![Answer::Close]);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Io, Delivery::Unknown));
    assert!(seen.request.is_some(), "the bank may have executed it");
}

#[test]
fn an_answer_cut_short_is_io_and_unknown() {
    let mut answer = b"HTTP/1.1 200 OK\r\nContent-Length: 400\r\n\r\n".to_vec();
    answer.extend_from_slice(&base64(b"only a part"));

    let (result, _) = exchange(&authority(), vec![Answer::Send(answer)]);

    assert_eq!(failure(result).0, Kind::Io);
}

#[test]
fn a_chunked_answer_cut_short_is_io_and_unknown() {
    let mut answer = http::chunked(&base64(&http::bank_message()), 16);
    answer.truncate(answer.len() - 30);

    let (result, _) = exchange(&authority(), vec![Answer::Send(answer)]);

    assert_eq!(failure(result).0, Kind::Io);
}

#[test]
fn an_answer_ended_by_closing_without_close_notify_may_be_cut_short() {
    // Only `close_notify` tells the end of such a body from a cut connection.
    let answer = http::close_delimited(&base64(&http::bank_message()));

    let (result, _) = exchange(&authority(), vec![Answer::SendAndDrop(answer)]);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Io, Delivery::Unknown));
}

#[test]
fn an_answer_that_is_not_http_is_a_decode_failure() {
    let (result, _) = exchange(&authority(), vec![Answer::Send(b"HNHBK:1:3+000000000042'\r\n\r\n".to_vec())]);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Decode, Delivery::Unknown));
}

#[test]
fn a_malformed_chunk_size_is_a_decode_failure() {
    let answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc\r\n0\r\n\r\n".to_vec();

    let (result, _) = exchange(&authority(), vec![Answer::Send(answer)]);

    assert_eq!(failure(result).0, Kind::Decode);
}

#[test]
fn a_body_that_is_not_base64_is_a_decode_failure() {
    let answer = http::response(200, "OK", &[], b"<html>Wartungsarbeiten</html>");

    let (result, _) = exchange(&authority(), vec![Answer::Send(answer)]);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Decode, Delivery::Unknown));
}

#[test]
fn a_transport_works_again_after_a_failure() {
    let answers = vec![Answer::Send(http::response(503, "Unavailable", &[], b"")), Answer::Send(http::ok(b"fine"))];
    let authority = authority();
    let server = Server::tls(authority.server(&[LOCAL]), answers);
    let mut transport = crate::support::client(&server, &authority);

    assert!(send(&mut transport).is_err());
    assert_eq!(transport.round_trip(b"again").unwrap(), b"fine");
}
