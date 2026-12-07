//! The facade through its public API, without a bank: what it refuses
//! before the transport is used, with an error that says why, and its
//! errors and auto traits. The flows against the mock bank are in
//! `tests/api`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

use kontofux_fints::error::SetupRequired;
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints_banking::{BankCode, Credentials, Error, Pin, Product, ProductId, Setup, UserId, blocking, client};

/// Counts the requests it is given and refuses each one.
#[derive(Clone, Default)]
struct Recorder(Arc<AtomicUsize>);

impl Recorder {
    fn record(&self) -> transport::Error {
        self.0.fetch_add(1, Ordering::SeqCst);
        transport::Error::new(Kind::Connect, Delivery::NotSent)
    }
}

impl kontofux_fints::blocking::Transport for Recorder {
    fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(self.record())
    }
}

impl kontofux_fints::client::Transport for Recorder {
    async fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(self.record())
    }
}

fn setup() -> Setup {
    Setup::builder(BankCode::germany("00000001").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

fn credentials() -> Credentials {
    Credentials::from(Pin::new("12345".to_owned()))
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

/// The protocol library's "set the access up first", in the facade's error.
fn needs_setup(error: &Error) -> bool {
    matches!(error, Error::Setup(SetupRequired::Synchronization))
}

#[test]
fn the_blocking_facade_refuses_before_the_transport_is_used() {
    let recorder = Recorder::default();
    let mut bank = blocking::Bank::builder(setup(), recorder.clone()).build();
    assert!(!bank.is_logged_in());

    let error = bank.login(&credentials()).unwrap_err();
    assert!(needs_setup(&error), "{error}");
    assert_eq!(error.dialog(), kontofux_fints_banking::DialogFate::Alive);

    // Without a dialog there is nothing to ask; ending none sends nothing.
    assert!(matches!(bank.accounts(&credentials()), Err(Error::NotLoggedIn)));
    assert!(bank.logout(&credentials()).is_ok());
    assert_eq!(recorder.0.load(Ordering::SeqCst), 0);

    assert_eq!(bank.setup().bank().code(), "00000001");
    assert!(bank.tan_methods().is_empty() && bank.known_accounts().is_empty());
    assert!(format!("{bank:?}").starts_with("Bank"));
}

#[test]
fn saved_state_that_is_none_is_refused_by_the_builder() {
    let result = blocking::Bank::builder(setup(), Recorder::default()).state(b"not a state");
    assert!(matches!(result, Err(Error::State(_))));
}

#[test]
fn the_async_facade_is_the_same() {
    let recorder = Recorder::default();
    let mut bank = client::Bank::builder(setup(), recorder.clone()).build();
    let error = block_on(bank.login(&credentials())).unwrap_err();
    assert!(needs_setup(&error), "{error}");
    assert!(matches!(block_on(bank.accounts(&credentials())), Err(Error::NotLoggedIn)));
    assert!(block_on(bank.logout(&credentials())).is_ok());
    assert_eq!(recorder.0.load(Ordering::SeqCst), 0);
}

#[test]
fn the_facade_s_futures_are_send_with_a_send_transport() {
    fn send_value<T: Send>(_: &T) {}
    let mut bank = client::Bank::builder(setup(), Recorder::default()).build();
    let credentials = credentials();
    send_value(&bank.login(&credentials));
    send_value(&bank.accounts(&credentials));
    send_value(&bank.logout(&credentials));
    send_value(&bank);
}

#[test]
fn errors_say_what_is_wrong_and_keep_their_source() {
    assert_eq!(Error::NotLoggedIn.to_string(), "no dialog is open: log in first");
    let write = Error::from(kontofux_fints_banking::statement::WriteError::Empty);
    assert_eq!(write.to_string(), "the document would contain no payment");
    assert!(std::error::Error::source(&write).is_some());
    assert!(std::error::Error::source(&Error::Busy).is_none());
}
