//! The bridge to the protocol library (feature `kontofux-fints`): a received
//! payload is read with the reader its format names, and a written pain.001
//! or pain.008 becomes the document an order submits, under the bank's
//! spelling.

use kontofux_fints::payload::{Payload, PayloadFormat, RequestedExecution};
use kontofux_fints::types::{Amount, Currency, Decimal as Value, SepaDescriptor};
use kontofux_fints_formats::pain001::{Account, Created, CreditTransfer, Initiation};
use kontofux_fints_formats::{Date, Decimal, Iban, Limits, bridge, pain001, pain008};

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
