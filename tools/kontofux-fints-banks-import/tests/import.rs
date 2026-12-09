//! The conversion on synthetic lists in the layout of the FinTS institute
//! list: made-up banks with codes starting with `0`, BICs of the country
//! `XX` and hosts under `.invalid`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kontofux_fints_banks::format::{self, Limits};
use kontofux_fints_banks::{BankCode, DataKind, Date, Directory, ProtocolVersion, Service};
use kontofux_fints_banks_import::{
    CsvError, Encoding, EncodingError, HEADER, Import, ImportError, Input, LeftOut, import,
};

/// The fixture: Windows-1252, CR LF, a name in quotes over two lines, an en
/// dash, a bank code with two rows, an invalid BIC, a plain `http`
/// address and the block of empty rows the real list ends with.
const FIXTURE: &[u8] = include_bytes!("data/institutes.csv");
/// What the fixture converts to, byte for byte.
const EXPECTED: &str = include_str!("data/institutes.expected.tsv");

/// The header as the list writes it, with its run of blanks.
const HEADER_LINE: &str = "Nr.;BLZ;BIC;Institut;Ort;RZ;Organisation;HBCI-Zugang DNS;HBCI- Zugang     IP-Adresse;\
    HBCI-Version;DDV;RDH-1;RDH-2;RDH-3;RDH-4;RDH-5;RDH-6;RDH-7;RDH-8;RDH-9;RDH-10;RAH-7;RAH-9;RAH-10;\
    PIN/TAN-Zugang URL;Version;Datum letzte Änderung";

fn column(name: &str) -> usize {
    HEADER.iter().position(|column| *column == name).unwrap()
}

/// A row of a bank with a PIN/TAN address (empty for none).
fn row(code: &str, name: &str, address: &str) -> Vec<String> {
    let mut row = vec![String::new(); HEADER.len()];
    row[column("Nr.")] = "1".to_owned();
    row[column("BLZ")] = code.to_owned();
    row[column("Institut")] = name.to_owned();
    row[column("Ort")] = "Musterstadt".to_owned();
    row[column("PIN/TAN-Zugang URL")] = address.to_owned();
    row[column("Datum letzte Änderung")] = "01.03.2026".to_owned();
    row
}

fn with(mut row: Vec<String>, name: &str, value: &str) -> Vec<String> {
    row[column(name)] = value.to_owned();
    row
}

fn list(rows: &[Vec<String>]) -> String {
    let mut text = format!("{HEADER_LINE}\r\n");
    for row in rows {
        text.push_str(&row.join(";"));
        text.push_str("\r\n");
    }
    text
}

fn convert_dated(text: &str, date: Option<Date>) -> Result<Import, ImportError> {
    import(&Input { bytes: text.as_bytes(), file_name: "list.csv", date })
}

fn convert(text: &str) -> Result<Import, ImportError> {
    convert_dated(text, None)
}

fn directory(import: &Import) -> Directory {
    let loaded = Directory::from_bytes(import.text.as_bytes()).unwrap();
    assert_eq!(loaded.skipped_total, 0, "{:?}", loaded.skipped);
    loaded.directory
}

fn code(value: &str) -> BankCode {
    BankCode::germany(value).unwrap()
}

/// The data lines, without the header and its `source` line.
fn banks_only(text: &str) -> Vec<&str> {
    text.lines().filter(|line| line.starts_with("B\t")).collect()
}

#[test]
fn the_fixture_converts_to_the_expected_file() {
    let import = import(&Input { bytes: FIXTURE, file_name: "institutes.csv", date: None }).unwrap();

    assert_eq!(import.text, EXPECTED);
    let report = &import.report;
    assert_eq!(report.encoding, Some(Encoding::Windows1252));
    assert_eq!((report.rows, report.empty_rows, report.banks), (10, 4, 5));
    assert_eq!(report.codes_with_several_rows, 1);
    assert_eq!(report.date, Some(Date::new(2026, 10, 12).unwrap()));
    assert_eq!(report.invalid_bics, [LeftOut { line: 7, bank_code: "00000020".to_owned(), value: "#NV".to_owned() }]);
    assert_eq!(report.left_out_addresses.len(), 1);
    assert_eq!(report.left_out_addresses[0].value, "http://fints.unsicher.invalid/");
    assert_eq!(report.towns.len(), 1);
    assert!(report.names.is_empty() && report.bics.is_empty() && report.services.is_empty());

    let directory = directory(&import);
    assert_eq!(directory.info().kind(), DataKind::Official);
    let source = &directory.info().sources()[0];
    assert!(source.contains("\"institutes.csv\""), "{source}");
    assert!(source.contains("SHA-256 ") && source.len() > 64, "{source}");
    // The name in quotes over two lines, the umlauts and the en dash of
    // Windows-1252, blanks around values gone.
    let musterbank = directory.by_bank_code(&code("00000010")).unwrap();
    assert_eq!(musterbank.name(), "Musterbank für Übungszwecke");
    assert_eq!(musterbank.location(), "Übungshausen");
    let sparkasse = directory.by_bank_code(&code("00000011")).unwrap();
    assert_eq!(sparkasse.name(), "Kreissparkasse Nirgendwo – Probe");
    assert_eq!(sparkasse.pin_tan_url(), Some("https://hbci.sparkasse-nirgendwo.invalid/"));
}

#[test]
fn the_same_banks_give_the_same_bytes_in_any_row_order() {
    let rows = [
        row("00000002", "Zweite Bank", "https://fints.zwei.invalid/"),
        row("00000001", "Erste Bank", "https://fints.eins.invalid/"),
        with(row("00000001", "Erste Bank", "https://fints.eins.invalid/"), "RDH-10", "ja"),
    ];
    let forward = convert(&list(&rows)).unwrap();
    assert_eq!(convert(&list(&rows)).unwrap().text, forward.text);

    let reversed: Vec<_> = rows.iter().rev().cloned().collect();
    let backward = convert(&list(&reversed)).unwrap();
    // Only the checksum of the input differs.
    assert_eq!(banks_only(&backward.text), banks_only(&forward.text));
    assert_ne!(backward.text, forward.text);
}

#[test]
fn the_columns_map_to_protocol_versions_and_services() {
    let mut rows = vec![
        with(row("00000001", "Nur Chipkarte", ""), "DDV", "ja"),
        row("00000002", "Nur PIN/TAN", "https://fints.pintan.invalid/"),
        row("00000003", "Nichts", ""),
        with(
            with(row("00000004", "Versionen", "https://fints.v.invalid/"), "HBCI-Version", "2.2"),
            "Version",
            "FinTS V3.0",
        ),
    ];
    let profiles: Vec<&str> =
        HEADER.iter().copied().filter(|name| name.starts_with("RDH-") || name.starts_with("RAH-")).collect();
    assert_eq!(profiles.len(), 13);
    for (index, profile) in profiles.iter().enumerate() {
        rows.push(with(row(&format!("{:08}", 100 + index), profile, ""), profile, "ja"));
    }
    let directory = directory(&convert(&list(&rows)).unwrap());

    let bank = |value: &str| directory.by_bank_code(&code(value)).unwrap();
    assert_eq!(bank("00000001").services(), [Service::ChipCard]);
    assert_eq!(bank("00000002").services(), [Service::PinTan]);
    assert!(bank("00000003").services().is_empty() && bank("00000003").protocols().is_empty());
    assert_eq!(bank("00000004").protocols(), [ProtocolVersion::HBCI_2_2, ProtocolVersion::FINTS_3_0]);
    for index in 0..profiles.len() {
        let bank = bank(&format!("{:08}", 100 + index));
        assert_eq!(bank.services(), [Service::KeyFile], "{}", bank.name());
    }
}

#[test]
fn a_list_in_utf8_gives_the_same_banks() {
    let windows = import(&Input { bytes: FIXTURE, file_name: "institutes.csv", date: None }).unwrap();
    let text: String = FIXTURE.iter().map(|&byte| if byte == 0x96 { '–' } else { char::from(byte) }).collect();
    for bytes in [text.as_bytes().to_vec(), [b"\xEF\xBB\xBF", text.as_bytes()].concat()] {
        let utf8 = import(&Input { bytes: &bytes, file_name: "institutes.csv", date: None }).unwrap();

        assert_eq!(utf8.report.encoding, Some(Encoding::Utf8));
        assert_eq!(banks_only(&utf8.text), banks_only(&windows.text));
    }
}

#[test]
fn bytes_in_no_known_encoding_are_refused() {
    let mut bytes = FIXTURE.to_vec();
    bytes.push(0x81);
    let error = import(&Input { bytes: &bytes, file_name: "x.csv", date: None }).unwrap_err();
    assert_eq!(error, ImportError::Encoding(EncodingError::Undefined(FIXTURE.len())));
}

#[test]
fn rows_of_one_bank_code_that_agree_on_the_address_become_one_bank() {
    let address = "https://fints.filialbank.invalid/";
    let rows = [
        with(with(row("00000005", "Filialbank Region Nord", address), "Ort", "Nordstadt"), "DDV", "ja"),
        with(row("00000005", "Filialbank", address), "Ort", "Hauptstadt"),
        with(
            with(row("00000005", "Filialbank", " https://fints.filialbank.invalid/ "), "Ort", "Nebenstadt"),
            "RAH-9",
            "ja",
        ),
        // A tie: the first name wins.
        row("00000006", "Erster Name", ""),
        row("00000006", "Zweiter Name", ""),
    ];
    let import = convert(&list(&rows)).unwrap();
    let directory = directory(&import);

    let bank = directory.by_bank_code(&code("00000005")).unwrap();
    assert_eq!(bank.name(), "Filialbank", "the most frequent name");
    assert_eq!(bank.location(), "Hauptstadt", "the town of the first row with that name");
    assert_eq!(bank.pin_tan_url(), Some(address));
    assert_eq!(bank.services(), [Service::PinTan, Service::KeyFile, Service::ChipCard], "all rows together");
    assert_eq!(directory.by_bank_code(&code("00000006")).unwrap().name(), "Erster Name");

    let report = &import.report;
    assert_eq!((report.banks, report.codes_with_several_rows), (2, 2));
    assert_eq!(report.names.len(), 2);
    assert_eq!(report.names[0].used, "Filialbank");
    assert_eq!(report.names[0].others, ["Filialbank Region Nord"]);
    assert_eq!(report.towns[0].others, ["Nordstadt", "Nebenstadt"]);
    assert_eq!(report.services, ["00000005"]);
}

#[test]
fn a_row_without_an_address_does_not_contradict_one_with_an_address() {
    let rows = [row("00000007", "Bank", ""), row("00000007", "Bank", "https://fints.bank.invalid/")];
    let directory = directory(&convert(&list(&rows)).unwrap());

    assert_eq!(directory.by_bank_code(&code("00000007")).unwrap().pin_tan_url(), Some("https://fints.bank.invalid/"));
}

#[test]
fn different_addresses_for_one_bank_code_stop_the_import_and_are_all_named() {
    let rows = [
        row("00000008", "Bank", "https://fints.a.invalid/"),
        row("00000009", "Andere Bank", "https://fints.c.invalid/"),
        row("00000008", "Bank", "https://fints.b.invalid/"),
        row("00000009", "Andere Bank", "http://fints.c.invalid/"),
        row("00000008", "Bank", ""),
    ];
    let error = convert(&list(&rows)).unwrap_err();

    let ImportError::Conflicts(conflicts) = &error else { panic!("{error}") };
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0].bank_code, "00000008");
    assert_eq!(
        conflicts[0].rows,
        [(2, "https://fints.a.invalid/".to_owned()), (4, "https://fints.b.invalid/".to_owned())]
    );
    assert_eq!(conflicts[1].rows.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [3, 5]);
    let message = error.to_string();
    assert!(message.contains("line 2: https://fints.a.invalid/") && message.contains("00000009"), "{message}");
}

#[test]
fn addresses_that_are_not_plain_https_are_left_out_and_reported() {
    let refused =
        ["http://fints.a.invalid/", "ftp://fints.b.invalid/", "https://user:pin@fints.c.invalid/", "fints.d.invalid"];
    let rows: Vec<_> = refused
        .iter()
        .enumerate()
        .map(|(index, address)| row(&format!("{:08}", 10 + index), "Bank", address))
        .collect();
    let import = convert(&list(&rows)).unwrap();
    let directory = directory(&import);

    assert_eq!(directory.len(), refused.len());
    for bank in &directory {
        assert!(bank.pin_tan_url().is_none() && !bank.offers(Service::PinTan), "{}", bank.bank_code());
    }
    let reported: Vec<&str> = import.report.left_out_addresses.iter().map(|left| left.value.as_str()).collect();
    assert_eq!(reported, refused);
    assert!(import.text.lines().all(|line| !line.contains("://") || line.contains("https://")), "{}", import.text);
}

#[test]
fn invalid_bics_are_left_out_and_reported() {
    let rows = [with(row("00000001", "Bank", ""), "BIC", "0"), with(row("00000002", "Bank", ""), "BIC", "BSPLXXM1XXX")];
    let import = convert(&list(&rows)).unwrap();
    let directory = directory(&import);

    assert!(directory.by_bank_code(&code("00000001")).unwrap().bic().is_none());
    assert!(directory.by_bank_code(&code("00000002")).unwrap().bic().is_some());
    assert_eq!(
        import.report.invalid_bics,
        [LeftOut { line: 2, bank_code: "00000001".to_owned(), value: "0".to_owned() }]
    );
}

#[test]
fn empty_rows_are_skipped() {
    let empty = vec![String::new(); HEADER.len()];
    let numbered = with(empty.clone(), "Nr.", "99");
    let mut text = list(&[row("00000001", "Bank", ""), empty, numbered]);
    text.push_str("\r\n");
    let import = convert(&text).unwrap();

    assert_eq!((import.report.rows, import.report.empty_rows, import.report.banks), (4, 3, 1));
}

#[test]
fn rows_the_tool_cannot_read_stop_the_import_naming_the_line() {
    let good = row("00000001", "Bank", "");
    let cases = [
        (with(good.clone(), "BLZ", "1234"), "BLZ"),
        (with(good.clone(), "BLZ", "1000000A"), "BLZ"),
        (with(good.clone(), "Institut", " "), "Institut"),
        (with(good.clone(), "DDV", "nein"), "DDV"),
        (with(good.clone(), "RAH-10", "x"), "RAH-10"),
        (with(good.clone(), "HBCI-Version", "3"), "HBCI-Version"),
        (with(good.clone(), "Version", "FinTS 3.0"), "Version"),
        (with(good.clone(), "Datum letzte Änderung", "2026-03-01"), "Datum letzte Änderung"),
    ];
    for (bad, column) in cases {
        let error = convert(&list(&[good.clone(), bad.clone()])).unwrap_err();

        assert!(
            matches!(&error, ImportError::Value { line: 3, column: found, .. } if *found == column),
            "{column}: {error}"
        );
    }
    let long_name = with(good.clone(), "Institut", &"x".repeat(121));
    assert!(matches!(
        convert(&list(&[long_name])).unwrap_err(),
        ImportError::Value { line: 2, column: "Institut", .. }
    ));
}

#[test]
fn rows_with_another_number_of_fields_or_broken_quotes_stop_the_import() {
    let good = row("00000001", "Bank", "");
    let mut short = good.clone();
    short.pop();
    let mut long = good.clone();
    long.push("extra".to_owned());
    for (bad, found) in [(short, HEADER.len() - 1), (long, HEADER.len() + 1)] {
        assert_eq!(
            convert(&list(&[good.clone(), bad])).unwrap_err(),
            ImportError::FieldCount { line: 3, expected: HEADER.len(), found }
        );
    }
    let unterminated = with(good.clone(), "Institut", "\"Bank");
    assert_eq!(convert(&list(&[unterminated])).unwrap_err(), ImportError::Csv(CsvError::UnterminatedQuote(2)));
    let after_quote = with(good, "Institut", "\"Bank\" AG");
    assert_eq!(convert(&list(&[after_quote])).unwrap_err(), ImportError::Csv(CsvError::TextAfterQuote(2)));
}

#[test]
fn a_header_the_tool_does_not_know_is_refused() {
    let body = list(&[row("00000001", "Bank", "")]);
    let body = body.split_once("\r\n").unwrap().1;
    let renamed = HEADER_LINE.replace("PIN/TAN-Zugang URL", "PIN/TAN URL");
    let swapped = HEADER_LINE.replace("BLZ;BIC", "BIC;BLZ");
    let added = format!("{HEADER_LINE};Bemerkung");
    let removed = HEADER_LINE.rsplit_once(';').unwrap().0.to_owned();
    let cases = [
        (renamed, 25, Some("PIN/TAN URL")),
        (swapped, 2, Some("BIC")),
        (added, 28, Some("Bemerkung")),
        (removed, 27, None),
        ("Bankleitzahl;Name".to_owned(), 1, Some("Bankleitzahl")),
    ];
    for (header, expected_column, expected_found) in cases {
        let error = convert(&format!("{header}\r\n{body}")).unwrap_err();

        let ImportError::Header { line: 1, column, found, .. } = &error else { panic!("{header}: {error}") };
        assert_eq!((*column, found.as_deref()), (expected_column, expected_found), "{header}");
    }
    // Blanks and line breaks inside a header cell are not a new layout.
    let spaced = HEADER_LINE.replace("HBCI- Zugang     IP-Adresse", "\"HBCI- Zugang\nIP-Adresse\"");
    assert!(convert(&format!("{spaced}\r\n{body}")).is_ok());
    assert_eq!(convert("").unwrap_err(), ImportError::NoHeader);
    assert_eq!(convert(&format!("{HEADER_LINE}\r\n")).unwrap_err(), ImportError::NoBanks);
}

#[test]
fn the_date_is_the_newest_change_unless_a_later_one_is_given() {
    let rows = [row("00000001", "Bank", ""), with(row("00000002", "Bank", ""), "Datum letzte Änderung", "12.10.2026")];
    let text = list(&rows);
    let newest = Date::new(2026, 10, 12).unwrap();
    assert_eq!(convert(&text).unwrap().report.date, Some(newest));

    let later = Date::new(2026, 10, 13).unwrap();
    let dated = convert_dated(&text, Some(later)).unwrap();
    assert_eq!(directory(&dated).info().date(), later);

    let earlier = Date::new(2026, 10, 11).unwrap();
    assert_eq!(
        convert_dated(&text, Some(earlier)).unwrap_err(),
        ImportError::DateBeforeChanges { given: earlier, newest }
    );

    let undated = list(&[with(row("00000001", "Bank", ""), "Datum letzte Änderung", "")]);
    assert_eq!(convert(&undated).unwrap_err(), ImportError::NoDate);
    assert_eq!(convert_dated(&undated, Some(later)).unwrap().report.date, Some(later));
}

#[test]
fn the_output_is_canonical_and_within_the_readers_limits() {
    let import = import(&Input { bytes: FIXTURE, file_name: "institutes.csv", date: None }).unwrap();
    let loaded = format::parse(import.text.as_bytes(), &Limits::default()).unwrap();

    assert_eq!(loaded.skipped_total, 0);
    assert_eq!(format::write(&loaded.directory), import.text);
}
