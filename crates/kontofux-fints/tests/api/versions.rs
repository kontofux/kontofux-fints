//! What the library sends to banks that offer older segment versions or
//! other account forms (docs/GUIDE.md "Bank specifics"): the highest
//! version both sides support, the `kti` that "Nationale Kontoverbindung
//! erlaubt" asks for, one camt version in `HKCAZ`.

use kontofux_fints::Error;
use kontofux_fints::error::EncodeError;
use kontofux_fints::error::NotOffered;
use kontofux_fints::feedback::{Diagnostic, Incomplete};
use kontofux_fints::op::{
    Accounts, Balance, CreditTransfer, DeleteStandingOrder, DepotStatement, DepotTransactions, ModifyStandingOrder,
    StandingOrderSchedule, StandingOrders, Statement, StatementFormat, SuspendStandingOrder,
};
use kontofux_fints::state::{SepaOrder, Service};
use kontofux_fints::types::OrderId;
use kontofux_fints::types::{AccountRef, SegmentId, SepaDescriptor};
use kontofux_fints_testkit::bank::{
    At, MockBalance, MockDepot, MockStandingOrder, MockStatement, MockTanMedium, PayeeOutcome, Reshape, Scenario,
    Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{done, run, session};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_bank_offering_only_version_5_gets_hksal_5_with_the_national_account,
    of_several_versions_the_highest_both_sides_support_is_sent,
    a_bank_offering_only_hkkaz_5_gets_its_statement,
    the_tan_media_are_listed_with_hktab_4,
    depot_statement_and_transactions_use_hkwpd_5_and_hkwdu_4,
    standing_orders_are_listed_and_deleted_in_version_2,
    held_orders_in_a_version_nobody_knows_are_left_out_and_said,
    a_standing_order_is_suspended_in_version_2,
    with_national_accounts_allowed_the_kti_carries_iban_bic_and_the_national_elements,
    with_national_accounts_forbidden_the_kti_carries_iban_and_bic_only,
    with_national_accounts_forbidden_an_account_without_bic_is_refused_before_sending,
    hkcaz_names_exactly_one_camt_version,
    an_instant_payment_is_sent_under_the_spelling_of_its_own_schema_list,
    an_instant_payment_in_a_schema_only_hispas_lists_is_refused_before_sending,
    the_capabilities_name_formats_retention_lead_days_and_batch_sizes,
    the_capabilities_name_what_a_batch_may_ask_for,
    a_request_beyond_the_banks_message_size_is_refused_before_sending,
    a_standing_order_listed_without_id_cannot_be_changed,
    a_schedule_part_the_bank_does_not_let_change_is_refused_before_sending,
);

/// The version in the head of a segment as written: `HKSAL:3:5+…` → 5.
fn version(segment: &[u8]) -> u16 {
    let head = segment.split(|byte| *byte == b'+').next().expect("a head");
    let head = std::str::from_utf8(head).expect("ASCII");
    head.split(':').nth(2).and_then(|version| version.parse().ok()).expect("a version")
}

/// The one segment `id` the bank received; its version.
fn sent_version(bank: &kontofux_fints_testkit::bank::MockBank, id: &str) -> u16 {
    let sent = bank.ledger().sent(id).into_iter().map(version).collect::<Vec<_>>();
    assert_eq!(sent.len(), 1, "one {id}: {sent:?}");
    sent[0]
}

fn with_balance(scenario: Scenario) -> Scenario {
    scenario.balance(MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2)))
}

fn a_bank_offering_only_version_5_gets_hksal_5_with_the_national_account<F: Flavour>() {
    // [HBCI 2.2] VII.2.2: comdirect and ING offer HISALS 5 only;
    // version 5 names the account with ktv.
    let scenario = with_balance(Scenario::new().segment_versions(Transaction::Balance, &[5]));
    let (bank, mut access) = session::<F>(scenario);

    let balances = done(access.execute(&fixtures::credentials(), Balance::of(fixtures::account()))).into_value();

    assert_eq!(balances.booked().amount(), fixtures::euros(100));
    assert_eq!(balances.booked_at().map(|(date, _)| date), Some(fixtures::date(1, 2)));
    assert_eq!(sent_version(&bank, "HKSAL"), 5);
    let hksal = bank.ledger().sent("HKSAL")[0].to_vec();
    assert!(String::from_utf8_lossy(&hksal).contains("+0532013000::280:"), "ktv: {}", String::from_utf8_lossy(&hksal));
}

fn of_several_versions_the_highest_both_sides_support_is_sent<F: Flavour>() {
    // [Formals D.6] a bank may list several versions; the client takes the
    // highest one it implements (a Sparkasse: HISALS 5 and 8).
    let scenario = with_balance(Scenario::new().segment_versions(Transaction::Balance, &[5, 8]));
    let (bank, mut access) = session::<F>(scenario);

    done(access.execute(&fixtures::credentials(), Balance::of(fixtures::account())));

    assert_eq!(sent_version(&bank, "HKSAL"), 8);
}

fn a_bank_offering_only_hkkaz_5_gets_its_statement<F: Flavour>() {
    // [HBCI 2.2] VII.2.1.1: comdirect's HIKAZS 5; HIKAZ 5 carries MT 940.
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(1));
    let scenario = Scenario::new().statement(statement).segment_versions(Transaction::StatementMt940, &[5]);
    let (bank, mut access) = session::<F>(scenario);

    let page = done(access.execute(&fixtures::credentials(), Statement::of(fixtures::account()))).into_value();

    assert!(page.booked.is_some(), "the MT 940 of HIKAZ 5");
    assert_eq!(sent_version(&bank, "HKKAZ"), 5);
}

fn the_tan_media_are_listed_with_hktab_4<F: Flavour>() {
    // [PINTAN E.2.1.4]: Deutsche Bank offers HITABS 2 and 4 only.
    let scenario = Scenario::new()
        .tan_media(vec![MockTanMedium::active(fixtures::tan_medium())])
        .segment_versions(Transaction::TanMedia, &[4]);
    let bank = kontofux_fints_testkit::bank::MockBank::new(scenario);
    let mut access = crate::support::flow::ready::<F>(&bank);

    let media = done(access.list_tan_media(&fixtures::credentials())).into_value();

    assert_eq!(media.iter().map(|medium| medium.name().clone()).collect::<Vec<_>>(), [fixtures::tan_medium()]);
    assert!(bank.ledger().sent("HKTAB").iter().all(|hktab| version(hktab) == 4));
}

/// The depot of the user parameter data (no IBAN, [Formals E.3]).
fn depot<D: Driver>(access: &D) -> AccountRef {
    let user = access.state().user().expect("the UPD arrived with the login");
    let found = user.accounts().iter().find(|account| account.permits(SegmentId::from_static("HKWPD")));
    found.expect("a depot in the UPD").reference().clone()
}

fn depot_statement_and_transactions_use_hkwpd_5_and_hkwdu_4<F: Flavour>() {
    // [HBCI 2.2] VII.4.3.1, VII.4.3.2: Sparkassen offer HIWPDS 5 and HIWDUS 4.
    let mock = MockDepot::new(fixtures::iban("DE97000000009900000001"))
        .holdings(vec![b":16R:GENL\r\n-".to_vec()])
        .transactions(vec![b":16R:GENL\r\n-".to_vec()]);
    let scenario = Scenario::new()
        .depot(mock)
        .segment_versions(Transaction::DepotStatement, &[5])
        .segment_versions(Transaction::DepotTransactions, &[4]);
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();

    let holdings = done(access.execute(&credentials, DepotStatement::of(depot(&access)))).into_value();
    let transactions = done(access.execute(&credentials, DepotTransactions::of(depot(&access)))).into_value();

    assert!(holdings.holdings.is_some() && transactions.transactions.is_some());
    assert_eq!((sent_version(&bank, "HKWPD"), sent_version(&bank, "HKWDU")), (5, 4));
}

fn standing_orders_are_listed_and_deleted_in_version_2<F: Flavour>() {
    // [CR0540] A.1.1.1.4, A.1.1.1.6: Deutsche Bank offers HICDBS and HICDLS
    // in version 2 only.
    let schedule = kontofux_fints::op::StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
    let scenario = Scenario::new()
        .standing_order(rent("SO-1"))
        .segment_versions(Transaction::StandingOrders, &[2])
        .segment_versions(Transaction::DeleteStandingOrder, &[2]);
    let (bank, mut access) = session::<F>(scenario);

    let orders = done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account()))).into_value();
    assert_eq!(orders.len(), 1);
    assert_eq!((orders[0].order_id().map(OrderId::as_str), orders[0].schedule()), (Some("SO-1"), &schedule));
    run(&mut access, DeleteStandingOrder::new(&orders[0])).unwrap();

    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::DeleteStandingOrder);
    assert_eq!((sent_version(&bank, "HKCDB"), sent_version(&bank, "HKCDL")), (2, 2));
}

fn held_orders_in_a_version_nobody_knows_are_left_out_and_said<F: Flavour>() {
    // Of three orders the second comes in version 9: an application that
    // keeps the list must not take the two for all of it.
    let hicdb = SegmentId::from_static("HICDB");
    for version in [1, 2] {
        let (find, replace) = (format!("HICDB:5:{version}:"), b"HICDB:5:9:".to_vec());
        let edit = Reshape::Bytes { segment: hicdb, find: find.into_bytes(), replace };
        let scenario =
            ["SO-1", "SO-2", "SO-3"].into_iter().fold(Scenario::new(), |bank, id| bank.standing_order(rent(id)));
        let scenario = scenario.segment_versions(Transaction::StandingOrders, &[version]);
        let (_bank, mut access) = session::<F>(scenario.reshape(At::Transaction(Transaction::StandingOrders), [edit]));

        let reply = done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account())));

        let ids: Vec<_> = reply.value().iter().map(|order| order.order_id().map(OrderId::as_str)).collect();
        assert_eq!(ids, [Some("SO-1"), Some("SO-3")]);
        let left_out = Diagnostic::Incomplete(Incomplete::EntriesLeftOut { segment: hicdb, count: 1 });
        assert_eq!(reply.diagnostics(), [left_out]);
    }
}

fn a_standing_order_is_suspended_in_version_2<F: Flavour>() {
    // [CR0540] A.1.1.1.3: HKCDU, HICDU, HICDUS 2 with Dauerauftragdetails
    // version 4; the highest version both sides support is sent.
    let scenario = Scenario::new()
        .standing_order(rent("SO-1"))
        .segment_versions(Transaction::StandingOrders, &[2])
        .segment_versions(Transaction::SuspendStandingOrder, &[1, 2]);
    let (bank, mut access) = session::<F>(scenario);
    let orders = done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account()))).into_value();

    let suspension = kontofux_fints::op::Suspension::times(2).unwrap();
    let receipt = run(&mut access, SuspendStandingOrder::new(&orders[0], suspension)).unwrap();

    assert_eq!(receipt.value().order_id().map(OrderId::as_str), Some("SO-1"));
    assert_eq!(bank.ledger().executed()[0].transaction(), Transaction::SuspendStandingOrder);
    assert_eq!(sent_version(&bank, "HKCDU"), 2);
}

/// The test account as `Accounts` lists it: IBAN, BIC and national form.
fn listed_account<D: Driver>(access: &mut D) -> AccountRef {
    let accounts = done(access.execute(&fixtures::credentials(), Accounts::all())).into_value();
    accounts[0].reference().clone()
}

/// The `HKSAL` the bank received, as text.
fn hksal(bank: &kontofux_fints_testkit::bank::MockBank) -> String {
    String::from_utf8_lossy(bank.ledger().sent("HKSAL")[0]).into_owned()
}

fn with_national_accounts_allowed_the_kti_carries_iban_bic_and_the_national_elements<F: Flavour>() {
    // [Messages B.3.2] with "Nationale Kontoverbindung erlaubt" J the kti
    // may carry both; Consorsbank, Postbank, norisbank and Deutsche Bank
    // need the national part.
    let (bank, mut access) = session::<F>(with_balance(Scenario::new().national_accounts(true)));
    let account = listed_account(&mut access);

    done(access.execute(&fixtures::credentials(), Balance::of(account)));

    let iban = fixtures::IBAN;
    assert!(hksal(&bank).contains(&format!("+{iban}:TESTDEFFXXX:0532013000::280:")), "{}", hksal(&bank));
}

fn with_national_accounts_forbidden_the_kti_carries_iban_and_bic_only<F: Flavour>() {
    // [Messages B.3.2] "so darf nur die internationale Kontoverbindung durch
    // IBAN und BIC verwendet werden": comdirect refuses the national part.
    let (bank, mut access) = session::<F>(with_balance(Scenario::new().national_accounts(false)));
    let account = listed_account(&mut access);

    done(access.execute(&fixtures::credentials(), Balance::of(account)));

    let iban = fixtures::IBAN;
    assert!(hksal(&bank).contains(&format!("+{iban}:TESTDEFFXXX+")), "{}", hksal(&bank));
}

fn with_national_accounts_forbidden_an_account_without_bic_is_refused_before_sending<F: Flavour>() {
    // An IBAN needs its BIC [Messages B.3.2] and the national form is not
    // allowed: refused with the field to fix, nothing sent.
    let (bank, mut access) = session::<F>(with_balance(Scenario::new().national_accounts(false)));

    let error = access.execute(&fixtures::credentials(), Balance::of(fixtures::account())).unwrap_err();

    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "bic" })), "{error:?}");
    assert!(bank.ledger().sent("HKSAL").is_empty());
}

fn hkcaz_names_exactly_one_camt_version<F: Flavour>() {
    // [Messages C.2.3.1.1.1] the element may repeat, but banks fail on
    // several versions: the first one the application
    // named that the bank lists.
    let statement =
        MockStatement::camt(fixtures::iban(fixtures::IBAN), fixtures::camt_052(), fixtures::camt_documents(1, 1));
    let scenario =
        Scenario::new().statement(statement).camt_schemas(vec![fixtures::camt_052_v2(), fixtures::camt_052()]);
    let (bank, mut access) = session::<F>(scenario);
    let request = Statement::of(fixtures::account())
        .prefer(StatementFormat::Camt)
        .camt_schemas([fixtures::camt_052(), fixtures::camt_052_v2()]);

    done(access.execute(&fixtures::credentials(), request));

    let hkcaz = String::from_utf8_lossy(bank.ledger().sent("HKCAZ")[0]).into_owned();
    assert!(hkcaz.contains("camt.052.001.08") && !hkcaz.contains("camt.052.001.02"), "{hkcaz}");
}

fn instant() -> CreditTransfer {
    CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1")).instant()
}

fn an_instant_payment_is_sent_under_the_spelling_of_its_own_schema_list<F: Flavour>() {
    // [Messages C.10.2.9.1] HIIPZS "Unterstützte SEPA-Datenformate" apply
    // instead of HISPAS; the bank spells the schema its own way: compared
    // by message and version, sent in the bank's spelling.
    let spelled = SepaDescriptor::new("sepade:xsd:pain.001.001.09.xsd").unwrap();
    let scenario = Scenario::new().transaction_formats(Transaction::InstantTransfer, vec![spelled.clone()]);
    let (bank, mut access) = session::<F>(scenario);

    assert_eq!(access.state().capabilities().sepa_schemas(SepaOrder::InstantTransfer), [spelled]);
    run(&mut access, instant()).unwrap();

    let hkipz = String::from_utf8_lossy(bank.ledger().sent("HKIPZ")[0]).into_owned();
    assert!(hkipz.contains("+sepade?:xsd?:pain.001.001.09.xsd+"), "{hkipz}");
}

fn an_instant_payment_in_a_schema_only_hispas_lists_is_refused_before_sending<F: Flavour>() {
    // HIIPZS lists only pain.001.001.03 while HISPAS lists .09: the instant
    // payment accepts .03 only, and the application can ask for it.
    let older = SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03").unwrap();
    let scenario = Scenario::new().transaction_formats(Transaction::InstantTransfer, vec![older.clone()]);
    let (bank, mut access) = session::<F>(scenario);

    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.sepa_schemas(SepaOrder::InstantTransfer), [older]);
    assert_eq!(capabilities.sepa_schemas(SepaOrder::Transfer), [fixtures::pain_001()]);
    let error = access.execute(&fixtures::credentials(), instant()).unwrap_err();

    assert!(matches!(error, Error::NotOffered(NotOffered::NotAllowed { .. })), "{error:?}");
    assert!(bank.ledger().sent("HKIPZ").is_empty());
}

fn the_capabilities_name_formats_retention_lead_days_and_batch_sizes<F: Flavour>() {
    // [Messages D] Speicherzeitraum, Minimale/Maximale Vorlaufzeit, Maximale
    // Anzahl …TransactionInformation, read from the version the library
    // would send.
    let scenario = Scenario::new().segment_versions(Transaction::StatementMt940, &[5]);
    let (_bank, access) = session::<F>(scenario);
    let capabilities = access.state().capabilities();

    assert_eq!(capabilities.statement_formats(), [StatementFormat::Mt940, StatementFormat::Camt]);
    assert_eq!(capabilities.camt_versions(), [fixtures::camt_052()]);
    assert!(capabilities.statement_retention_days(StatementFormat::Mt940).is_some_and(|days| days > 0));
    assert!(capabilities.statement_retention_days(StatementFormat::Camt).is_some_and(|days| days > 0));
    assert!(capabilities.lead_days(Service::ScheduledTransfer).is_some());
    assert_eq!(capabilities.lead_days(Service::Balance), None);
    assert!(capabilities.max_batch_transactions(Service::BatchTransfer).is_some_and(|max| max > 0));
    assert_eq!(capabilities.max_batch_transactions(Service::Balance), None);
}

fn the_capabilities_name_what_a_batch_may_ask_for<F: Flavour>() {
    // [Messages D] "Einzelbuchung erlaubt"; [VOP D] "Maximale Anzahl
    // CreditTransferTransactionInformation Opt-In", 0 for no limit.
    let checking = || Scenario::new().payee_check(PayeeOutcome::Match);
    let (_bank, access) = session::<F>(checking().max_checked_transactions(25));
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.single_bookings_allowed(Service::BatchTransfer), Some(true));
    assert_eq!(capabilities.single_bookings_allowed(Service::DirectDebitCore), Some(false));
    assert_eq!(capabilities.single_bookings_allowed(Service::DirectDebitB2b), Some(false));
    assert_eq!(capabilities.single_bookings_allowed(Service::InstantBatchTransfer), None, "HIIPMS does not say");
    assert_eq!(capabilities.single_bookings_allowed(Service::Transfer), None);
    assert_eq!(capabilities.max_checked_transactions(), Some(25));

    let (_bank, access) = session::<F>(checking().single_bookings(false).max_checked_transactions(0));
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.single_bookings_allowed(Service::BatchTransfer), Some(false));
    assert_eq!(capabilities.max_checked_transactions(), None, "no limit");

    let (_bank, access) = session::<F>(Scenario::new().not_offered(Transaction::BatchTransfer));
    let capabilities = access.state().capabilities();
    assert_eq!(capabilities.single_bookings_allowed(Service::BatchTransfer), None, "no batches");
    assert_eq!(capabilities.max_checked_transactions(), None, "no check");
}

fn a_request_beyond_the_banks_message_size_is_refused_before_sending<F: Flavour>() {
    // [Formals D.2] "Zu große Nachrichten dürfen nicht zur Versendung
    // freigegeben werden": a 2 kB document beyond 1 kB.
    let (bank, mut access) = session::<F>(Scenario::new().max_message_kib(1));
    let document = kontofux_fints::payload::SepaDocument::new(fixtures::pain_001(), vec![b' '; 2048]);
    let transfer = CreditTransfer::new(fixtures::account(), document);

    let error = access.execute(&fixtures::credentials(), transfer).unwrap_err();

    let limit = match &error {
        Error::Limit(limit) => limit,
        other => panic!("expected the bank's limit, got {other:?}"),
    };
    assert_eq!((limit.kind(), limit.max()), (kontofux_fints::limits::LimitKind::BankMessageLen, 1024));
    assert!(bank.ledger().sent("HKCCS").is_empty());
}

/// The rent order `id` (empty: listed without an id), monthly on the 1st.
fn rent(id: &str) -> MockStandingOrder {
    let schedule = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 1).unwrap();
    MockStandingOrder::new(fixtures::iban(fixtures::IBAN), id, fixtures::transfer_document(80_000, "RENT"), schedule)
}

fn a_standing_order_listed_without_id_cannot_be_changed<F: Flavour>() {
    // [Messages C.10.2.3.2] Auftragsidentifikation "M: … wurde vom Institut
    // erteilt": unlike a deletion, a change needs it.
    let (bank, mut access) = session::<F>(Scenario::new().standing_order(rent("")));
    let order =
        done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account()))).into_value().remove(0);
    let change =
        ModifyStandingOrder::new(&order, fixtures::transfer_document(85_000, "RENT"), order.schedule().clone());

    let error = access.execute(&fixtures::credentials(), change).unwrap_err();

    assert!(matches!(error, Error::Invalid(EncodeError::Missing { field: "order_id" })), "{error:?}");
    assert!(bank.ledger().sent("HKCDN").is_empty());
}

fn a_schedule_part_the_bank_does_not_let_change_is_refused_before_sending<F: Flavour>() {
    // [Messages C.10.2.3.2] "Ausführungstag änderbar" N; the application can
    // ask first (`standing_order_changes`) and disable the field.
    let scenario = Scenario::new().standing_order(rent("SO-1")).fixed_standing_order_schedule();
    let (bank, mut access) = session::<F>(scenario);
    let changes = access.state().capabilities().standing_order_changes().expect("HICDNS");
    assert!(!changes.day && !changes.schedule_changeable() && changes.amount);
    assert_eq!((changes.min_lead_days, changes.max_lead_days), (1, 360), "the lead days of a dated change");
    let deletion = access.state().capabilities().standing_order_deletion().expect("HICDLS");
    assert!(!deletion.dated && !deletion.order_data_required);
    assert_eq!((deletion.min_lead_days, deletion.max_lead_days), (1, 360));
    let order =
        done(access.execute(&fixtures::credentials(), StandingOrders::of(fixtures::account()))).into_value().remove(0);
    let new_day = StandingOrderSchedule::monthly(fixtures::date(2, 1), 1, 15).unwrap();
    let change = ModifyStandingOrder::new(&order, fixtures::transfer_document(80_000, "RENT"), new_day);

    let error = access.execute(&fixtures::credentials(), change).unwrap_err();

    assert!(
        matches!(error, Error::NotOffered(NotOffered::NotAllowed { what: "changing the execution day", .. })),
        "{error:?}"
    );
    assert!(bank.ledger().sent("HKCDN").is_empty());
    let same = ModifyStandingOrder::new(&order, fixtures::transfer_document(85_000, "RENT"), order.schedule().clone());
    run(&mut access, same).unwrap();
}
