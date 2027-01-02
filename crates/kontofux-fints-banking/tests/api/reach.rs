//! The facade is all an application needs: it
//! implements the traits, reads the challenges and names every type of the
//! stable calls through `kontofux_fints_banking` alone. This file names no
//! path of the protocol library's crate; the last test keeps it so.
//!
//! The list of types is the result of a mechanical check: every type that
//! the facade's documentation links to the protocol library from a
//! signature, a field or a required trait method (not only from a trait
//! implementation) is re-exported (docs/API.md §3.6).

use std::sync::{Arc, Mutex};

use kontofux_fints_banking::store::{self, Durability, Generation, MemoryStore, Record};
use kontofux_fints_banking::{AccessId, EmbeddedChallenge, VERSION, blocking};
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::env::FixedClock;
use kontofux_fints_testkit::fixtures;

use crate::support::flow::done;

/// A store of the application's own, written with the facade's paths: it
/// keeps what the access asks for in a memory store and notes how durable
/// each write had to be.
struct NotingStore {
    inner: MemoryStore,
    durabilities: Arc<Mutex<Vec<Durability>>>,
}

impl blocking::Store for NotingStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, store::Error> {
        blocking::Store::load(&mut self.inner, access)
    }

    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        durability: Durability,
    ) -> Result<(), store::Error> {
        self.durabilities.lock().unwrap().push(durability);
        blocking::Store::replace(&mut self.inner, access, expected, record, durability)
    }
}

#[test]
fn the_version_is_the_package_s() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let version = manifest.lines().find_map(|line| line.strip_prefix("version = \"")).unwrap();
    assert_eq!(Some(VERSION), version.strip_suffix('"'));
}

#[test]
fn an_application_s_store_is_written_with_the_facade_alone() {
    let mock = MockBank::new(Scenario::new());
    let durabilities = Arc::new(Mutex::new(Vec::new()));
    let store = NotingStore { inner: MemoryStore::new(), durabilities: Arc::clone(&durabilities) };
    let mut bank =
        blocking::Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).store(store).load().unwrap();
    let credentials = fixtures::credentials();

    done(bank.synchronize(&credentials));
    bank.select_tan_method(fixtures::tan_method()).unwrap();
    done(bank.login(&credentials));

    assert!(!durabilities.lock().unwrap().is_empty(), "the access keeps its record in the application's store");
}

#[test]
fn an_embedded_challenge_is_read_with_the_facade_alone() {
    // [HHD 1.3] chipTAN data in front of the text: `CHLGUC`, four digits of
    // length, the data, `CHLGTEXT`, the text.
    let split = EmbeddedChallenge::split("CHLGUC0012290888134473CHLGTEXT Bitte TAN eingeben").unwrap();

    assert_eq!((split.data(), split.text()), ("290888134473", "Bitte TAN eingeben"));
}

/// Names a type: compiles only if its path is reachable.
fn reachable<T: ?Sized>() {}

#[test]
fn every_type_the_stable_calls_name_is_reachable_through_the_facade() {
    use kontofux_fints_banking as facade;

    // Root: challenges, setup, state, outcomes, identifiers.
    reachable::<facade::SecurityMethod>();
    reachable::<facade::OrderStage>();
    reachable::<facade::SetupIncomplete>();
    reachable::<(facade::Permission, facade::SepaOrder, facade::StatementFormat, facade::TanPresentation)>();
    reachable::<(facade::DialogId, facade::ElementRef, facade::Language, facade::Protocol, facade::SegmentId)>();
    reachable::<(facade::SepaDescriptor, facade::Touchdown, facade::InvalidReason, facade::Weekday)>();
    // Modules of details.
    reachable::<(facade::compat::Conformance, facade::compat::QuirkTable, facade::compat::QuirkRule)>();
    reachable::<(facade::compat::Deviation, facade::compat::DeviationKind, facade::compat::Location)>();
    reachable::<(facade::compat::Quirk, facade::compat::Match, facade::compat::Symptom)>();
    reachable::<(facade::feedback::Class, facade::feedback::Known, facade::feedback::Scope)>();
    reachable::<(facade::feedback::EndFailure, facade::feedback::Incomplete)>();
    reachable::<(facade::protocol::Error, facade::protocol::SecurityError, facade::protocol::MessageError)>();
    reachable::<(facade::protocol::EncodeError, facade::protocol::SegmentError, facade::protocol::ElementError)>();
    reachable::<(facade::protocol::WireError, facade::protocol::CryptoError, facade::protocol::MediumError)>();
    reachable::<(facade::store::Durability, facade::env::Direction, facade::env::OsEntropy)>();
    reachable::<(facade::client::BlockingStore<MemoryStore>, facade::client::BoxStore<'static>)>();
    reachable::<facade::client::BoxTransport<'static>>();
    reachable::<(Box<dyn facade::client::DynStore>, Box<dyn facade::client::DynTransport>)>();
    reachable::<(facade::statement::InvalidCharacter, facade::statement::LimitKind)>();
    reachable::<(facade::statement::Schema, facade::statement::Message)>();
    reachable::<(facade::statement::Address, facade::statement::Card, facade::statement::CreditLine)>();
    reachable::<(facade::statement::AmountDetails, facade::statement::AmountKind, facade::statement::NamedAmount)>();
    reachable::<(facade::statement::Charge, facade::statement::ChargeBearer, facade::statement::Tax)>();
    reachable::<(facade::statement::ExchangeRate, facade::statement::Interest, facade::statement::InterestRate)>();
    reachable::<(facade::statement::DateTime, facade::statement::TimeRange, facade::statement::TransactionDates)>();
    reachable::<(facade::statement::StructuredRemittance, facade::statement::ReferredDocument)>();
    reachable::<(facade::statement::DocumentAmount, facade::statement::DocumentAmountKind)>();
    reachable::<(facade::statement::OtherField, facade::statement::OtherReference)>();
    reachable::<(facade::statement::ReturnDetails, facade::statement::Summary, facade::statement::Totals)>();
    reachable::<(facade::AccountLimit, facade::AccountLimitKind, facade::RecipientAccount)>();
    reachable::<(facade::ReturnableDebit, facade::ReturnReason, facade::DebitReturns)>();
    reachable::<(facade::TrustedPayee, facade::TrustedPayeeDetails, facade::TrustedPayeeSummary)>();
    reachable::<(facade::TrustedPayeeChanges, facade::PinLength)>();
    reachable::<(facade::ExemptionOrder, facade::ExemptionOrderDetails, facade::ExemptionOrderSummary)>();
    reachable::<(facade::ExemptionKind, facade::ExemptionAccounts, facade::MaritalStatus)>();
    // Operations of `execute` and their outputs.
    reachable::<(facade::ops::OperationKind, facade::ops::StatementPage, facade::ops::Booked)>();
    reachable::<(facade::ops::DepotStatementPage, facade::ops::DepotTransactionsPage, facade::ops::PriceQuality)>();
    reachable::<(facade::ops::SecurityRef, facade::ops::ReferenceKind, facade::ops::SecuritiesOrderRef)>();
    reachable::<(facade::ops::InformationRef, facade::ops::InformationKind, facade::ops::ImportantInformation)>();
    reachable::<(facade::ops::TargetMarketCriterion, facade::ops::CodeValue, facade::ops::StatementReceipt)>();
    reachable::<(facade::ops::ReceiptStatus, facade::ops::DocumentFormat, facade::ops::Removal)>();
    reachable::<(facade::ops::MobileRegistration, facade::ops::RequestedExecution)>();
    paged::<facade::ops::Accounts>();
}

/// Names the trait that continues a paged operation of `execute`.
fn paged<O: kontofux_fints_banking::ops::Paged>() {}

#[cfg(feature = "directory")]
#[test]
fn the_directory_s_types_are_reachable_through_the_facade() {
    use kontofux_fints_banking::directory;

    reachable::<(directory::DataInfo, directory::Limits, directory::LoadError, directory::Loaded)>();
    reachable::<(directory::InvalidEntry, directory::ProtocolVersion, directory::Service)>();
    reachable::<(directory::Skipped, directory::SkipReason)>();
}

#[test]
fn this_file_names_nothing_of_the_protocol_library_s_crate() {
    let source = include_str!("reach.rs");
    let core_path = concat!("kontofux_fints", "::");

    assert!(!source.contains(core_path), "name it through kontofux_fints_banking");
}
