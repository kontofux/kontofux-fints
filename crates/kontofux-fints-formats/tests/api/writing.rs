//! Writing: building an `Initiation`, choosing the schema with the bank,
//! writing, the `Document`, `WriteError`, and the explicit
//! transliteration.

use kontofux_fints_formats::charset::CharacterSet;
use kontofux_fints_formats::pain001::{self, Account, Created, CreditTransfer, Initiation, Remittance};
use kontofux_fints_formats::{Date, Decimal, Format, Iban, WriteError, charset, detect};

fn created() -> Created {
    Created { date: Date::new(2026, 11, 18).unwrap(), hour: 12, minute: 0, second: 5 }
}

fn initiation(creditor_name: &str) -> Initiation {
    let debtor = Account::new("Max Mustermann", Iban::parse("DE89 3704 0044 0532 0130 00").unwrap());
    let creditor = Account::new(creditor_name, Iban::parse("DE17123456780000000001").unwrap());
    let transfer = CreditTransfer::new(creditor, Decimal::new(1_250, 2).unwrap())
        .with_remittance(Remittance::Unstructured("Rechnung 42".to_owned()));
    Initiation::new("MSG-2026-11-18-1", created(), debtor).with_transfer(transfer)
}

#[test]
fn a_transfer_is_written_in_the_schema_chosen_with_the_bank() {
    let offered = ["urn:iso:std:iso:20022:tech:xsd:pain.001.001.03", "sepade.pain.001.001.09.xsd"];
    let (schema, position) = pain001::choose(&offered).unwrap();
    assert_eq!(offered[position], "sepade.pain.001.001.09.xsd");
    let document = pain001::write(&initiation("Erika Mustermann"), schema).unwrap();
    assert_eq!(document.schema(), schema);
    assert_eq!(detect(document.xml()), Some(Format::Iso20022(schema)));
    let bytes = document.clone().into_xml();
    assert_eq!(bytes, document.xml());
}

#[test]
fn a_refused_transfer_says_which_field_and_why() {
    let error = pain001::write(&initiation("José Müller"), pain001::SUPPORTED[0]).unwrap_err();
    assert_eq!(error.to_string(), "Nm: character 'é' at position 3 is not allowed");
    assert_eq!(WriteError::Code { field: "Purp" }.to_string(), "Purp is not a valid code");
}

#[test]
fn names_keep_their_umlauts_unless_the_strict_set_is_chosen() {
    // The German banks' character set is the default; the basic EPC set is
    // an explicit choice.
    let document = pain001::write(&initiation("Erika Müller"), pain001::SUPPORTED[0]).unwrap();
    assert!(String::from_utf8(document.into_xml()).unwrap().contains("<Nm>Erika Müller</Nm>"));
    let strict = pain001::write_with(&initiation("Erika Müller"), pain001::SUPPORTED[0], CharacterSet::Epc);
    assert_eq!(strict.unwrap_err().to_string(), "Nm: character 'ü' at position 7 is not allowed");
}

#[test]
fn the_application_decides_to_convert_and_the_writer_accepts_the_result() {
    let name = charset::convert("Nm", "José Müller").unwrap().into_converted();
    let document = pain001::write(&initiation(&name), pain001::SUPPORTED[0]).unwrap();
    assert!(String::from_utf8(document.into_xml()).unwrap().contains("<Nm>Jose Mueller</Nm>"));
}

#[test]
fn an_instant_transfer_is_marked_on_the_initiation() {
    let instant = initiation("Erika Mustermann").with_instant();
    assert!(instant.is_instant() && !initiation("Erika Mustermann").is_instant());
    let document = pain001::write(&instant, pain001::SUPPORTED[0]).unwrap();
    assert!(String::from_utf8(document.into_xml()).unwrap().contains("<Cd>INST</Cd>"));
}

#[test]
fn a_document_prints_its_schema_and_length_only() {
    let document = pain001::write(&initiation("Erika Mustermann"), pain001::SUPPORTED[0]).unwrap();
    let debug = format!("{document:?}");
    assert!(debug.contains("pain.001.001.09") && !debug.contains("Erika") && !debug.contains("Rechnung"), "{debug}");
}
