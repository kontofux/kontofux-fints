//! Compile-time assertions of the `Send` and `Sync` properties that
//! docs/ARCHITECTURE.md §12.3 promises. If one of them stops holding, this
//! file stops compiling.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kontofux_fints::client::{BoxFuture, BoxStoreFuture, DynStore, DynTransport};
use kontofux_fints::dialog::{
    Anonymous, Authenticated, Dialog, Exec, Executed, Login, Open, Opened, Progress, Transmit,
};
use kontofux_fints::feedback::{Rejection, Reply};
use kontofux_fints::op::{Balance, CreditTransfer, Statement, TanMedia};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{AnyChallenge, Challenge, Resume, Step};
use kontofux_fints::setup::AccessId;
use kontofux_fints::setup::{Product, Setup};
use kontofux_fints::state::AccessState;
use kontofux_fints::store::{self, Durability, Generation, MemoryStore, Record};
use kontofux_fints::transport::{self, Delivery, Kind};
use kontofux_fints::types::{BankCode, Pin, ProductId, Tan, UserId};
use kontofux_fints::{Error, blocking, client};
use kontofux_fints_testkit::env::InsecureCountingEntropy;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

fn send_and_sync<T: Send + Sync>() {}
fn send<T: Send>() {}
fn send_value<T: Send>(_: &T) {}

#[test]
fn values_are_send_and_sync() {
    // The engine's values.
    send_and_sync::<Dialog<Anonymous>>();
    send_and_sync::<Dialog<Authenticated>>();
    send_and_sync::<Transmit<Open<Authenticated>>>();
    send_and_sync::<Transmit<Exec<CreditTransfer>>>();
    send_and_sync::<Progress<Exec<Balance>>>();
    send_and_sync::<Opened<Authenticated>>();
    send_and_sync::<Executed<Statement>>();
    // State and continuations.
    send_and_sync::<AccessState>();
    send_and_sync::<Setup>();
    send_and_sync::<Challenge<CreditTransfer>>();
    send_and_sync::<Challenge<Login>>();
    send_and_sync::<Resume<CreditTransfer>>();
    send_and_sync::<AnyChallenge>();
    send_and_sync::<Step<Reply<()>, Login>>();
    // What the drivers hand out.
    send_and_sync::<client::DialogState>();
    send_and_sync::<Reply<()>>();
    // Errors can cross threads and be boxed as `dyn Error + Send + Sync`.
    send_and_sync::<Error>();
    send_and_sync::<transport::Error>();
    send_and_sync::<Rejection>();
    let _: Box<dyn std::error::Error + Send + Sync + 'static> = Box::new(Error::Cancelled);
    // Secrets.
    send_and_sync::<Pin>();
    send_and_sync::<Tan>();
    send_and_sync::<Credentials>();
}

/// A transport that is `Send` and whose future is `Send`.
struct Offline;

fn refused() -> transport::Error {
    transport::Error::new(Kind::Connect, Delivery::NotSent)
}

impl client::Transport for Offline {
    async fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(refused())
    }
}

impl blocking::Transport for Offline {
    fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(refused())
    }
}

impl DynTransport for Offline {
    fn round_trip_dyn<'a>(&'a mut self, _request: &'a [u8]) -> BoxFuture<'a> {
        Box::pin(async { Err(refused()) })
    }
}

/// A store that is `Send` and whose futures are `Send`.
struct Nowhere;

impl client::Store for Nowhere {
    async fn load(&mut self, _access: &AccessId) -> Result<Option<Record>, store::Error> {
        Ok(None)
    }

    async fn replace(
        &mut self,
        _: &AccessId,
        _: Option<Generation>,
        _: &Record,
        _: Durability,
    ) -> Result<(), store::Error> {
        Ok(())
    }
}

impl DynStore for Nowhere {
    fn load_dyn<'a>(&'a mut self, _access: &'a AccessId) -> BoxStoreFuture<'a, Option<Record>> {
        Box::pin(async { Ok(None) })
    }

    fn replace_dyn<'a>(
        &'a mut self,
        _access: &'a AccessId,
        _expected: Option<Generation>,
        _record: &'a Record,
        _durability: Durability,
    ) -> BoxStoreFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

#[test]
fn an_access_is_send_when_its_transport_is() {
    send::<client::Access<Offline>>();
    send::<blocking::Access<Offline>>();
    send::<client::Access<Box<dyn DynTransport + Send>>>();
    send::<blocking::Access<Box<dyn blocking::Transport + Send>>>();
    // The store is one more part that must be `Send`.
    send::<client::Access<Offline, MemoryStore>>();
    send::<client::Access<Offline, Nowhere>>();
    send::<client::Access<Offline, Box<dyn DynStore + Send>>>();
    send::<blocking::Access<Offline, Box<dyn blocking::Store + Send>>>();
    send_and_sync::<kontofux_fints::outcome::Intent>();
    send_and_sync::<kontofux_fints::types::OrderRef>();
    send_and_sync::<store::Record>();
    send_and_sync::<store::Error>();
}

#[test]
fn driver_futures_are_send_with_a_send_transport() {
    let pin = Credentials::from(Pin::new("12345".to_owned()));

    let mut access = client::Access::builder(setup(), Offline).entropy(InsecureCountingEntropy::default()).build();
    send_value(&access.fetch_bank_parameters());
    send_value(&access.synchronize(&pin));
    send_value(&access.open(&pin));

    send_value(&access.list_tan_media(&pin));

    // The same holds for a transport chosen at run time.
    let boxed: Box<dyn DynTransport + Send> = Box::new(Offline);
    let mut access = client::Access::builder(setup(), boxed).entropy(InsecureCountingEntropy::default()).build();
    send_value(&access.open(&pin));
    send_value(&access.synchronize(&pin));

    // And with a store: a plain one and one chosen at run time.
    send_value(
        &client::Access::builder(setup(), Offline).entropy(InsecureCountingEntropy::default()).store(Nowhere).load(),
    );
    let mut access = block_on(
        client::Access::builder(setup(), Offline).entropy(InsecureCountingEntropy::default()).store(Nowhere).load(),
    )
    .unwrap();
    send_value(&access.open(&pin));
    send_value(&access.save());
    let dynamic: Box<dyn DynStore + Send> = Box::new(Nowhere);
    let mut access = block_on(
        client::Access::builder(setup(), Offline).entropy(InsecureCountingEntropy::default()).store(dynamic).load(),
    )
    .unwrap();
    send_value(&access.synchronize(&pin));
    send_value(&access.discard_challenge());
}

/// The futures of the calls that need a session or a continuation. Only the
/// engine creates those values, so these functions are compiled, not called.
#[allow(dead_code)]
fn session_futures_are_send_with_a_send_transport(
    access: &mut client::Access<Offline>,
    pin: &Credentials,
    statement: Statement,
    transfer: Resume<CreditTransfer>,
    login: Resume<Login>,
) {
    send_value(&access.execute(pin, statement.clone()));
    send_value(&access.resume(pin, transfer));
    send_value(&access.resume(pin, login));
    let mut pages = access.pages(pin, statement);
    send_value(&pages.next());
    drop(pages);
    send_value(&access.end(pin));
}

#[allow(dead_code)]
fn session_futures_are_send_with_a_boxed_send_transport(
    access: &mut client::Access<Box<dyn DynTransport + Send>>,
    pin: &Credentials,
    statement: Statement,
    media: Resume<TanMedia>,
) {
    send_value(&access.execute(pin, statement));
    send_value(&access.resume(pin, media));
    send_value(&access.end(pin));
}
