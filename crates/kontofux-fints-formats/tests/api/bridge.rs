//! The bridge to the protocol library (feature `kontofux-fints`): a received
//! payload is read with the reader its format names, and a written pain.001
//! or pain.008 becomes the document an order submits, under the bank's
//! spelling.

use kontofux_fints::payload::{Payload, PayloadFormat, RequestedExecution};
use kontofux_fints::types::{Amount, Currency, Decimal as Value, SepaDescriptor};
use kontofux_fints_formats::bridge::Slot;
use kontofux_fints_formats::pain001::{Account, Created, CreditTransfer, Initiation};
use kontofux_fints_formats::{
    Date, Decimal, DiagnosticKind, EntryStatus, Iban, Limits, Read, Statement, bridge, pain001, pain008,
};

use crate::support::vector;

#[test]
fn a_statement_payload_is_read_with_the_reader_its_format_names() {
    let payload = Payload::new(PayloadFormat::Mt940, vector("mt940/two_days.sta"));
    let read = bridge::read_statements(&payload, &Limits::default()).unwrap();
    assert_eq!(read.value.len(), 2);
    let descriptor = SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08").unwrap();
    let payload = Payload::new(PayloadFormat::Sepa(descriptor), vector("camt/camt052_v08.xml"));
    assert_eq!(bridge::read_statements(&payload, &Limits::default()).unwrap().value[0].entries().len(), 2);
}

#[test]
fn a_written_transfer_is_submitted_under_the_bank_s_descriptor() {
    let descriptors = [
        SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03").unwrap(),
        SepaDescriptor::new("sepade.pain.001.001.09.xsd").unwrap(),
    ];
    let (schema, descriptor) = bridge::choose_pain001(&descriptors).unwrap();
    let created = Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 };
    let debtor = Account::new("Max Mustermann", Iban::parse("DE89370400440532013000").unwrap());
    let creditor = Account::new("Erika Mustermann", Iban::parse("DE17123456780000000001").unwrap());
    let initiation = Initiation::new("MSG-1", created, debtor)
        .with_transfer(CreditTransfer::new(creditor, Decimal::new(1, 2).unwrap()));
    let document = pain001::write(&initiation, schema).unwrap();
    let xml = document.xml().to_vec();
    let submitted = bridge::sepa_document(document, descriptor).unwrap();
    assert_eq!(submitted.descriptor().as_str(), "sepade.pain.001.001.09.xsd");
    assert_eq!(submitted.xml(), xml.as_slice());
    // The facts a single order checks: one transfer, at once.
    assert_eq!(submitted.transactions(), Some(1));
    assert_eq!(submitted.requested_execution(), Some(RequestedExecution::AsSoonAsPossible));

    let day = Date::new(2026, 12, 24).unwrap();
    let dated = pain001::write(&initiation.with_execution_date(day), schema).unwrap();
    let submitted = bridge::sepa_document(dated, descriptor).unwrap();
    assert_eq!(submitted.requested_execution(), Some(RequestedExecution::On(day)));
}

#[test]
fn a_written_direct_debit_is_submitted_with_its_sum_under_the_bank_s_descriptor() {
    // The pain.008 schema comes from the bank's "SEPA Lastschrift
    // Kunde-Bank" descriptors, not from its pain.001 ones [Messages
    // C.10.2.5.4.1]; the submitted document carries its sum, which a batch
    // order states or is checked against [Messages C.10.3.2.2.1].
    let descriptors = [
        SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09").unwrap(),
        SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.008.001.08").unwrap(),
    ];
    let (schema, descriptor) = bridge::choose_pain008(&descriptors).unwrap();
    assert_eq!(descriptor, &descriptors[1]);
    let created = Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 };
    let creditor = Account::new("Sportverein Musterstadt e.V.", Iban::parse("DE89370400440532013000").unwrap());
    let creditor_id = pain008::CreditorId::new("DE98ZZZ09999999999").unwrap();
    let debit = |iban: &str, cents| {
        let debtor = Account::new("Erika Mustermann", Iban::parse(iban).unwrap());
        pain008::DirectDebit::new(debtor, Decimal::new(cents, 2).unwrap(), pain008::Mandate::new("M-1", created.date))
    };
    let initiation = pain008::Initiation::new("MSG-1", created, creditor, creditor_id, Date::new(2026, 12, 1).unwrap())
        .with_debit(debit("DE17123456780000000001", 4_800))
        .with_debit(debit("DE33123456780000000004", 2_400));
    let document = pain008::write(&initiation, schema).unwrap();
    let xml = document.xml().to_vec();

    let submitted = bridge::sepa_document(document, descriptor).unwrap();

    assert_eq!(submitted.descriptor(), &descriptors[1]);
    assert_eq!(submitted.xml(), xml.as_slice());
    let sum = Amount { value: Value::new(7_200, 2).unwrap(), currency: Currency::EUR };
    assert_eq!(submitted.control_sum(), Some(sum));
    assert_eq!(submitted.requested_execution(), None, "a direct debit has a collection date instead");
}

#[test]
fn a_written_direct_debit_carries_its_count_and_scheme() {
    // A single debit submits one debit of its scheme [Messages C.10.2.5,
    // C.10.2.5.4.1 "lediglich CORE", C.10.2.6.2.1 "lediglich B2B"]: the
    // protocol library reads no XML, so the writer states both
    // (`NbOfTxs`, `LclInstrm/Cd`) for the order to check before sending.
    let descriptors = [SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.008.001.08").unwrap()];
    let (schema, descriptor) = bridge::choose_pain008(&descriptors).unwrap();
    let created = Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 };
    let creditor = Account::new("Sportverein Musterstadt e.V.", Iban::parse("DE89370400440532013000").unwrap());
    let creditor_id = pain008::CreditorId::new("DE98ZZZ09999999999").unwrap();
    let debit = |cents| {
        let debtor = Account::new("Erika Mustermann", Iban::parse("DE17123456780000000001").unwrap());
        pain008::DirectDebit::new(debtor, Decimal::new(cents, 2).unwrap(), pain008::Mandate::new("M-1", created.date))
    };
    let initiation = pain008::Initiation::new("MSG-1", created, creditor, creditor_id, Date::new(2026, 12, 1).unwrap())
        .with_instrument(pain008::LocalInstrument::B2b)
        .with_debit(debit(4_800))
        .with_debit(debit(2_400));
    let submitted = bridge::sepa_document(pain008::write(&initiation, schema).unwrap(), descriptor).unwrap();
    assert_eq!(submitted.transactions(), Some(2));
    assert_eq!(submitted.debit_scheme(), Some(kontofux_fints::payload::DebitScheme::B2b));
}

#[test]
fn a_written_transfer_carries_its_count_and_no_debit_scheme() {
    let descriptors = [SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09").unwrap()];
    let (schema, descriptor) = bridge::choose_pain001(&descriptors).unwrap();
    let created = Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 };
    let debtor = Account::new("Max Mustermann", Iban::parse("DE89370400440532013000").unwrap());
    let creditor = Account::new("Erika Mustermann", Iban::parse("DE17123456780000000001").unwrap());
    let initiation = Initiation::new("MSG-1", created, debtor)
        .with_transfer(CreditTransfer::new(creditor, Decimal::new(1, 2).unwrap()));
    let submitted = bridge::sepa_document(pain001::write(&initiation, schema).unwrap(), descriptor).unwrap();
    assert_eq!(submitted.transactions(), Some(1));
    assert_eq!(submitted.debit_scheme(), None);
}

/// A camt.052 of `version` with one debit of 1.00 for each of `statuses`,
/// the XML in the place of `Sts`, between balances that a booked entry each
/// for `booked` of them explains.
fn report(version: &str, statuses: &[&str], booked: usize) -> Payload {
    let entries: String = statuses
        .iter()
        .map(|status| format!("<Ntry><Amt Ccy=\"EUR\">1.00</Amt><CdtDbtInd>DBIT</CdtDbtInd>{status}</Ntry>"))
        .collect();
    let balance = |code: &str, amount: usize| {
        format!(
            "<Bal><Tp><CdOrPrtry><Cd>{code}</Cd></CdOrPrtry></Tp><Amt Ccy=\"EUR\">{amount}.00</Amt>\
             <CdtDbtInd>CRDT</CdtDbtInd><Dt><Dt>2026-01-02</Dt></Dt></Bal>"
        )
    };
    let balances = [balance("OPBD", 100), balance("CLBD", 100 - booked)].concat();
    let schema = format!("urn:iso:std:iso:20022:tech:xsd:camt.052.001.{version}");
    let document = format!(
        "<Document xmlns=\"{schema}\"><BkToCstmrAcctRpt><Rpt><Id>R</Id>{balances}{entries}</Rpt></BkToCstmrAcctRpt>\
         </Document>"
    );
    Payload::new(PayloadFormat::Sepa(SepaDescriptor::new(&schema).unwrap()), document.into_bytes())
}

/// The status of each entry.
fn statuses(read: &Read<Vec<Statement>>) -> Vec<EntryStatus> {
    read.value.iter().flat_map(|statement| statement.entries()).map(|entry| entry.status()).collect()
}

/// `code` as either version writes a status.
fn sts(version: &str, code: &str) -> String {
    if version == "02" { format!("<Sts>{code}</Sts>") } else { format!("<Sts><Cd>{code}</Cd></Sts>") }
}

#[test]
fn the_slot_gives_a_camt_entry_without_a_usable_status_its_own() {
    // [Messages C.2.3.1.1.1] "Nicht gebuchte camt-Umsätze" holds what is
    // not booked, whatever the bank forgot or misspelt; a status the reader
    // knows is the bank's word [DK 7.2.6].
    use DiagnosticKind::{MissingField, StatusFromSlot, UnknownCode};
    use EntryStatus::{Booked, Future, Information, Pending};
    let read = |version, status: &str, slot, booked| {
        let read = bridge::read_statements_in(&report(version, &[status], booked), &Limits::default(), slot).unwrap();
        let kinds: Vec<_> = read.diagnostics.iter().map(|diagnostic| diagnostic.kind).collect();
        assert_eq!(read.inconsistencies, 0, "{version} {status} {slot:?}: {kinds:?}");
        assert!(read.value[0].is_complete());
        (statuses(&read)[0], kinds)
    };
    for version in ["02", "08"] {
        let (unknown, information, future) = (sts(version, "XXXX"), sts(version, "INFO"), sts(version, "FUTR"));
        for missing in ["", "<Sts/>", "<Sts> </Sts>", "<Sts><Cd/></Sts>", "<Sts><Prtry> </Prtry></Sts>"] {
            assert_eq!(read(version, missing, Slot::Pending, 0), (Pending, vec![MissingField, StatusFromSlot]));
        }
        // A term of the bank's own is unknown, unless it is one of the codes.
        let own = ["VORGEMERKT", "book"].map(|term| format!("<Sts><Prtry>{term}</Prtry></Sts>"));
        let coded = |code: &str| format!("<Sts><Prtry>{code}</Prtry></Sts>");
        for slot in [Slot::Pending, Slot::Booked] {
            assert_eq!(read(version, &coded("PDNG"), slot, 0), (Pending, vec![]));
            assert_eq!(read(version, &coded("INFO"), slot, 0), (Information, vec![]));
            assert_eq!(read(version, &coded("FUTR"), slot, 0), (Future, vec![]));
        }
        assert_eq!(read(version, &coded("BOOK"), Slot::Booked, 1), (Booked, vec![]));
        for unknown in [&unknown, &own[0], &own[1]] {
            assert_eq!(read(version, unknown, Slot::Pending, 0), (Pending, vec![UnknownCode, StatusFromSlot]));
            assert_eq!(read(version, unknown, Slot::Booked, 0), (Information, vec![UnknownCode]));
        }
        for slot in [Slot::Pending, Slot::Booked] {
            assert_eq!(read(version, &information, slot, 0), (Information, vec![]));
            assert_eq!(read(version, &future, slot, 0), (Future, vec![]));
            assert_eq!(read(version, &sts(version, "PDNG"), slot, 0), (Pending, vec![]));
        }
        assert_eq!(read(version, &sts(version, "BOOK"), Slot::Booked, 1), (Booked, vec![]));
    }
}

#[test]
fn a_missing_status_in_the_booked_slot_is_booked_and_the_balances_add_up() {
    // The reader alone takes the entry for information and the closing
    // balance for wrong; booked, it is right.
    for version in ["02", "08"] {
        for missing in ["", "<Sts/>"] {
            let payload = report(version, &[missing, &sts(version, "BOOK")], 2);
            let alone = bridge::read_statements(&payload, &Limits::default()).unwrap();
            assert_eq!((statuses(&alone)[0], alone.inconsistencies), (EntryStatus::Information, 1));

            let read = bridge::read_statements_in(&payload, &Limits::default(), Slot::Booked).unwrap();

            assert_eq!((statuses(&read), read.inconsistencies), (vec![EntryStatus::Booked; 2], 0));
        }
    }
}

#[test]
fn the_slot_decides_for_every_entry_whatever_diagnostics_are_kept() {
    // The diagnostics are bounded, and an unknown code is a notice that is
    // the first to go; what the user sees must not depend on that.
    let mixed = ["", "<Sts>XXXX</Sts>", "<Sts>INFO</Sts>", "<Sts>XXXX</Sts>", ""];
    let payload = report("02", &mixed, 0);
    let mut limits = Limits::default();
    for kept in [0, 1, 1_000] {
        limits.max_diagnostics = kept;
        let read = bridge::read_statements_in(&payload, &limits, Slot::Pending).unwrap();
        use EntryStatus::{Information, Pending};
        assert_eq!(statuses(&read), [Pending, Pending, Information, Pending, Pending]);
        assert_eq!(read.diagnostics.len() + read.suppressed, 5, "four entries and the slot's word on the statement");
    }
}

#[test]
fn the_slot_finds_its_entries_beside_unreadable_ones_and_in_every_statement() {
    let rpt = |entries: &str| format!("<Rpt><Id>R</Id>{entries}</Rpt>");
    let entry = |status: &str| format!("<Ntry><Amt Ccy=\"EUR\">1.00</Amt><CdtDbtInd>DBIT</CdtDbtInd>{status}</Ntry>");
    let unreadable = "<Ntry><Amt Ccy=\"EUR\">x</Amt></Ntry>";
    let first = rpt(&[&entry("<Sts>INFO</Sts>"), unreadable, &entry("")].concat());
    let second = rpt(&[entry("<Sts>XXXX</Sts>"), entry("<Sts>FUTR</Sts>")].concat());
    let schema = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02";
    let document =
        format!("<Document xmlns=\"{schema}\"><BkToCstmrAcctRpt>{first}{second}</BkToCstmrAcctRpt></Document>");
    let payload = Payload::new(PayloadFormat::Sepa(SepaDescriptor::new(schema).unwrap()), document.into_bytes());

    let read = bridge::read_statements_in(&payload, &Limits::default(), Slot::Pending).unwrap();

    use EntryStatus::{Future, Information, Pending};
    assert_eq!(statuses(&read), [Information, Pending, Pending, Future]);
    assert_eq!(read.value[0].unreadable().len(), 1);
}
