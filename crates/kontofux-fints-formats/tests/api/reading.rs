//! Reading: detection, the readers, `Read`, `Diagnostic`, `Limits`,
//! `ReadError`, the two-level model with its flat view, and redaction.

use std::error::Error;

use kontofux_fints_formats::{
    BalanceKind, DiagnosticKind, Format, Limits, Read, ReadError, Statement, Transaction, detect, mt940,
};

use crate::support::{assert_send_sync, vector};

/// Reads any statement document the way the crate documentation suggests:
/// detect, then the reader of the format.
fn read_statements(document: &[u8], limits: &Limits) -> Result<Read<Vec<Statement>>, ReadError> {
    match detect(document) {
        Some(Format::Mt940 | Format::Mt942) => mt940::read(document, limits),
        #[cfg(feature = "xml")]
        Some(Format::Iso20022(_)) => kontofux_fints_formats::camt::read(document, limits),
        _ => Err(ReadError::NotRecognised),
    }
}

#[test]
fn a_detected_document_is_read_by_the_reader_of_its_format() {
    let limits = Limits::default();
    let mt940 = read_statements(&vector("mt940/statement.sta"), &limits).unwrap();
    assert_eq!(mt940.value.len(), 1);
    let mt942 = read_statements(&vector("mt942/interim.sta"), &limits).unwrap();
    assert_eq!(mt942.value[0].entries().len(), 2);
    #[cfg(feature = "xml")]
    {
        let camt = read_statements(&vector("camt/camt053_v08.xml"), &limits).unwrap();
        assert_eq!(camt.value[0].entries().len(), 5);
    }
}

#[test]
fn a_reader_error_is_a_standard_error_that_says_what_is_wrong() {
    fn first_statement_id(document: &[u8]) -> Result<Option<String>, Box<dyn Error>> {
        let read = mt940::read(document, &Limits::default())?;
        Ok(read.value.first().and_then(|statement| statement.id().map(str::to_owned)))
    }
    assert_eq!(first_statement_id(&vector("mt940/statement.sta")).unwrap().as_deref(), Some("STARTUMSE"));
    let error = first_statement_id(b"\r\n:20:STARTUMSE\r\n:28C:1\r\n-\r\n").unwrap_err();
    // The line of the message is named.
    assert_eq!(error.to_string(), "the document is malformed at :25: (line 2)");
}

#[test]
fn limits_are_set_field_by_field_from_the_defaults() {
    let mut limits = Limits::default();
    limits.max_entries = 2;
    let error = mt940::read(&vector("mt940/statement.sta"), &limits).unwrap_err();
    assert_eq!(error.to_string(), "the document exceeds a limit (Entries)");
}

#[test]
fn diagnostics_say_what_was_tolerated_and_where() {
    let read = mt940::read(&vector("mt940/unknown_fields.sta"), &Limits::default()).unwrap();
    assert!(!read.is_clean());
    let first = &read.diagnostics[0];
    assert_eq!(first.kind, DiagnosticKind::UnknownField);
    // Line 1 is the leading line end of the document.
    assert_eq!((first.location.line, first.location.field.as_str()), (Some(5), ":NS:"));
}

#[test]
fn entries_and_their_transactions_are_walked_in_two_levels_or_flat() {
    let read = mt940::read(&vector("mt940/statement.sta"), &Limits::default()).unwrap();
    let statement = &read.value[0];
    let mut names = Vec::new();
    for entry in statement.entries() {
        for transaction in entry.transactions() {
            names.push(transaction.counterparty().and_then(|party| party.name()).unwrap_or("?").to_owned());
        }
    }
    let flat: Vec<String> = statement
        .transactions()
        .map(|transaction: Transaction<'_>| {
            transaction.counterparty().and_then(|party| party.name()).unwrap_or("?").to_owned()
        })
        .collect();
    assert_eq!(names, flat);
    assert_eq!(
        statement.balance(BalanceKind::Closing).map(|balance| balance.amount().to_string()).as_deref(),
        Some("1234.56 EUR")
    );
}

#[test]
fn statements_do_not_print_personal_data() {
    let read = mt940::read(&vector("mt940/statement.sta"), &Limits::default()).unwrap();
    let debug = format!("{read:?}");
    for personal in ["Erika", "Mustermann", "DE17123456780000000001", "0532013000", "Rechnung", "M-0815"] {
        assert!(!debug.contains(personal), "{personal} in {debug}");
    }
}

#[test]
fn results_can_be_sent_to_and_shared_with_other_threads() {
    assert_send_sync::<Read<Vec<Statement>>>();
    assert_send_sync::<ReadError>();
    #[cfg(feature = "xml")]
    {
        assert_send_sync::<Read<kontofux_fints_formats::pain002::StatusReport>>();
        assert_send_sync::<kontofux_fints_formats::pain001::Document>();
        assert_send_sync::<kontofux_fints_formats::pain001::Initiation>();
    }
}

#[cfg(feature = "xml")]
#[test]
fn a_status_report_is_read_after_its_detection() {
    use kontofux_fints_formats::iso20022::Message;
    use kontofux_fints_formats::pain002::{self, Status};

    let document = vector("pain002/rejected_v10.xml");
    let Some(Format::Iso20022(schema)) = detect(&document) else { panic!("not detected") };
    assert_eq!(schema.message(), Message::Pain002);
    assert!(pain002::SUPPORTED.contains(&schema));
    let report = pain002::read(&document, &Limits::default()).unwrap().value;
    let rejected: Vec<_> = report
        .transactions()
        .iter()
        .filter(|transaction| transaction.status() == &Status::Rejected)
        .filter_map(|transaction| transaction.end_to_end_id())
        .collect();
    assert_eq!(rejected, ["SAL-11-003"]);
}
