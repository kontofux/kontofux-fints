//! A round trip given up when the application cancels it
//! (`Transport::round_trip_cancellable`): connecting, the handshake and the
//! wait for the answer end within a moment of the cancellation, with the
//! delivery the contract asks for (`NotSent` only before any byte of the
//! request was written).

use std::thread;
use std::time::Duration;

use kontofux_fints::blocking::Transport;
use kontofux_fints::cancel::CancelToken;
use kontofux_fints::transport::{Delivery, Error, Kind};

use crate::support::http;
use crate::support::{Answer, Authority, LOCAL, Server, TIMEOUT, client, failure, pinned, timed};

/// How long after the start of the round trip the test cancels it.
const CANCEL_AFTER: Duration = Duration::from_millis(200);

fn authority() -> Authority {
    Authority::new("Cancel test root")
}

/// One cancellable round trip that another thread cancels after
/// [`CANCEL_AFTER`]; its result and how long it took.
fn cancelled_round_trip(transport: &mut kontofux_fints_http::HttpsTransport) -> (Result<Vec<u8>, Error>, Duration) {
    let token = CancelToken::new();
    let canceller = token.clone();
    let cancelling = thread::spawn(move || {
        thread::sleep(CANCEL_AFTER);
        canceller.cancel();
    });
    let outcome = timed(|| transport.round_trip_cancellable(&http::client_message(), &token));
    cancelling.join().unwrap();
    outcome
}

#[test]
fn a_cancelled_token_sends_nothing() {
    let server = Server::answering(authority().server(&[LOCAL]), http::ok(b"never"));
    let mut transport = client(&server, &authority());
    let token = CancelToken::new();
    token.cancel();

    let (kind, delivery, _) = failure(transport.round_trip_cancellable(&http::client_message(), &token));

    assert_eq!((kind, delivery), (Kind::Cancelled, Delivery::NotSent));
    assert!(server.finish_now().is_empty(), "no connection was made");
}

#[test]
fn waiting_for_the_answer_ends_on_cancellation_and_leaves_the_delivery_unknown() {
    let authority = authority();
    let server = Server::tls(authority.server(&[LOCAL]), vec![Answer::SendAndHold(Vec::new(), TIMEOUT * 8)]);
    let mut transport = client(&server, &authority);

    let (result, elapsed) = cancelled_round_trip(&mut transport);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Cancelled, Delivery::Unknown));
    assert!(elapsed < TIMEOUT / 2, "took {elapsed:?}");
}

#[test]
fn a_handshake_ends_on_cancellation_before_anything_is_sent() {
    let server = Server::silent(TIMEOUT * 4);
    let mut transport = pinned(&server.url("/pintan"), &authority()).build().unwrap();

    let (result, elapsed) = cancelled_round_trip(&mut transport);

    let (kind, delivery, _) = failure(result);
    assert_eq!((kind, delivery), (Kind::Cancelled, Delivery::NotSent));
    assert!(elapsed < TIMEOUT / 2, "took {elapsed:?}");
    assert!(!http::contains(&server.finish()[0].raw, b"POST"), "nothing of the request was sent");
}

#[test]
fn a_round_trip_that_is_not_cancelled_completes() {
    let authority = authority();
    let server = Server::answering(authority.server(&[LOCAL]), http::ok(&http::bank_message()));
    let mut transport = client(&server, &authority);

    let answer = transport.round_trip_cancellable(&http::client_message(), &CancelToken::new()).unwrap();

    assert_eq!(answer, http::bank_message());
}
