//! [Messages C.2.1.1.3.3 to C.2.1.1.3.6] HKEKA, HIEKA and HIEKAS in
//! versions 3 to 6, [Messages D "Parameter Kontoauszug" #2,
//! "Kontoauszugsformat" #3, "Berichtszeitraum" #2].

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::electronic::statement::{
    HiekaV3, HiekaV4, HiekaV5, HiekaV6, HiekasV3, HiekasV4, HiekasV5, HiekasV6, Hkeka, HkekaV3, HkekaV4, HkekaV5,
    HkekaV6,
};
use kontofux_fints::v3::segment::business::electronic::{ReportPeriod, StatementFormatCode, StatementParameters};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{Family, Role};

use super::{KTI, KTV, MT940, RECEIPT_CODE, bin, wire};
use crate::business::values::{BIC, IBAN, bic, bytes, date, iban, kti, ktv, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::segments::{
    an, assert_decodes, assert_encode_fails, assert_encodes, assert_rejects, assert_round_trip, num,
};

fn period() -> ReportPeriod {
    ReportPeriod { start: date(2026, 11, 1), end: Some(date(2026, 11, 30)) }
}

fn hkeka6() -> HkekaV6 {
    HkekaV6 {
        account: kti(),
        format: Some(StatementFormatCode::Printable),
        number: None,
        year: None,
        max_entries: None,
        touchdown: None,
        document_id: None,
    }
}

#[test]
fn every_version_is_a_row_of_the_specification() {
    // [Messages C.2.1.1.3.3 to .6] "Kennung HKEKA ... Version 3 to 6",
    // "HIEKA", "HIEKAS"; versions 1 and 2 are "Nicht mehr zur Umsetzung
    // empfohlen" and not implemented.
    assert_eq!(segment_row::<HkekaV3>(), ("HKEKA".to_owned(), 3, Role::Request));
    assert_eq!(segment_row::<HkekaV6>(), ("HKEKA".to_owned(), 6, Role::Request));
    assert_eq!(segment_row::<HiekaV5>(), ("HIEKA".to_owned(), 5, Role::Response));
    assert_eq!(segment_row::<HiekasV6>(), ("HIEKAS".to_owned(), 6, Role::Parameter));
    assert_eq!(Hkeka::IMPLEMENTED, &[3, 4, 5, 6]);
}

#[test]
fn hkeka3_names_the_account_as_ktv() {
    // [Messages C.2.1.1.3.3] Kontoverbindung Auftraggeber `ktv` #2;
    // Kontoauszugsformat 1 = S.W.I.F.T. MT 940 [D "Kontoauszugsformat" #3].
    let request = HkekaV3 {
        account: ktv(),
        format: Some(StatementFormatCode::Mt940),
        number: None,
        year: None,
        max_entries: None,
        touchdown: None,
    };
    let bytes = format!("HKEKA:3:3+{KTV}+1'");
    assert_encodes(&request, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &request);
}

#[test]
fn hkeka4_and_5_name_the_account_as_kti() {
    // [Messages C.2.1.1.3.4, .5] Kontoverbindung international `kti`; an
    // empty statement number asks for the current statement (4) or for all
    // not fetched yet (5).
    let four = HkekaV4 { account: kti(), format: None, number: None, year: None, max_entries: None, touchdown: None };
    let bytes = format!("HKEKA:3:4+{KTI}'");
    assert_encodes(&four, 3, None, bytes.as_bytes());
    assert_round_trip::<HkekaV4>(bytes.as_bytes());

    let five = HkekaV5 {
        account: kti(),
        format: Some(StatementFormatCode::Printable),
        number: Some(num(11)),
        year: Some(num(2026)),
        max_entries: None,
        touchdown: Some(touchdown("EKA-2")),
    };
    let bytes = format!("HKEKA:3:5+{KTI}+3+11+2026++EKA-2'");
    assert_encodes(&five, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &five);
}

#[test]
fn hkeka6_asks_by_document_id() {
    // [Messages C.2.1.1.3.6] Dokumenten-ID `an ..256` as element 8, "N/J
    // erlaubt".
    let request = HkekaV6 { document_id: Some(an("DOC-2026-11")), ..hkeka6() };
    let bytes = format!("HKEKA:3:6+{KTI}+3+++++DOC-2026-11'");
    assert_encodes(&request, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &request);
    assert_round_trip::<HkekaV6>(bytes.as_bytes());
}

#[test]
fn hkeka6_never_carries_number_and_document_id() {
    // [Messages C.2.1.1.3.6] Belegungsrichtlinien "Dokumenten-ID":
    // Kontoauszugsnummer J, Dokumenten-ID J "nicht zulässig".
    let both = HkekaV6 { number: Some(num(11)), document_id: Some(an("DOC-2026-11")), ..hkeka6() };
    assert_encode_fails(&both, EncodeError::NotAllowed { field: "document_id" });
    let bytes = format!("HKEKA:3:6+{KTI}+3+11++++DOC-2026-11'");
    assert_rejects::<HkekaV6>(bytes.as_bytes(), kontofux_fints::v3::segment::SegmentError::malformed("document_id"));
}

#[test]
fn hkeka_table() {
    // [Messages C.2.1.1.3.5] account M; Kontoauszugsformat `code` 1, 2, 3;
    // number `num ..5` > 0, year `num 4` > 0, Maximale Anzahl Einträge
    // `num ..4` > 0.
    missing::<HkekaV5>(&[(b"HKEKA:3:5++3'", "account")]);
    let cases = [
        (format!("HKEKA:3:5+{KTI}+4'"), "format"),
        (format!("HKEKA:3:5+{KTI}+3+0'"), "number"),
        (format!("HKEKA:3:5+{KTI}+3+123456'"), "number"),
        (format!("HKEKA:3:5+{KTI}+3+11+0'"), "year"),
        (format!("HKEKA:3:5+{KTI}+3+++0'"), "max_entries"),
    ];
    let cases: Vec<(&[u8], &'static str)> = cases.iter().map(|(bytes, field)| (bytes.as_bytes(), *field)).collect();
    malformed::<HkekaV5>(&cases);
}

#[test]
fn hieka3_carries_the_statement_in_the_chosen_format() {
    // [Messages C.2.1.1.3.3] HIEKA 3: format, Berichtszeitraum #2, the
    // statement `bin`, the optional texts, the account's IBAN and BIC,
    // names and the Quittungscode `bin`.
    let statement = HiekaV3 {
        format: StatementFormatCode::Mt940,
        period: period(),
        booked: bytes(MT940),
        closing_info: None,
        terms: None,
        advertisement: None,
        iban: Some(iban(IBAN)),
        bic: Some(bic(BIC)),
        name: Some(an("Erika Mustermann")),
        name2: None,
        name_suffix: None,
        receipt_code: Some(bytes(RECEIPT_CODE)),
    };
    let encoded = wire(&[
        b"HIEKA:5:3:3+1+20261101:20261130+",
        &bin(MT940),
        format!("++++{IBAN}+{BIC}+Erika Mustermann+++").as_bytes(),
        &bin(RECEIPT_CODE),
        b"'",
    ]);
    assert_decodes(&encoded, &statement);
    assert_encodes(&statement, 5, Some(3), &encoded);
}

#[test]
fn hieka5_numbers_the_statement_as_field_28c() {
    // [Messages C.2.1.1.3.5] Erstellungsdatum, Kontoauszugsjahr and
    // -nummer before the statement; "Die Kontoauszugsnummer muss der
    // Kontoauszugsnummer im Feld 28C des MT 940 entsprechen".
    let statement = HiekaV5 {
        format: StatementFormatCode::Mt940,
        period: period(),
        created: Some(date(2026, 12, 1)),
        year: Some(num(2026)),
        number: Some(num(11)),
        booked: bytes(MT940),
        closing_info: Some(kontofux_fints::v3::segment::element::Txt::new("Abschluss zum 30.11.").unwrap()),
        terms: None,
        advertisement: None,
        iban: None,
        bic: None,
        name: None,
        name2: None,
        name_suffix: None,
        receipt_code: None,
    };
    let encoded = wire(&[b"HIEKA:5:5:3+1+20261101:20261130+20261201+2026+11+", &bin(MT940), b"+Abschluss zum 30.11.'"]);
    assert_decodes(&encoded, &statement);
    assert_round_trip::<HiekaV5>(&encoded);
}

#[test]
fn hieka6_may_carry_a_document_id_and_an_open_period() {
    // [Messages C.2.1.1.3.6] Dokumenten-ID as element 17; [D
    // "Berichtszeitraum" #2] Endedatum O.
    let encoded = wire(&[b"HIEKA:5:6:3+3+20261101++++", &bin(b"%PDF-1.7"), b"++++++++++DOC-2026-11'"]);
    let decoded = crate::support::segments::decode::<HiekaV6>(&encoded).unwrap().segment;
    assert_eq!(decoded.format, StatementFormatCode::Printable);
    assert_eq!(decoded.period, ReportPeriod { start: date(2026, 11, 1), end: None });
    assert_eq!(decoded.document_id, Some(an("DOC-2026-11")));
    assert_round_trip::<HiekaV6>(&encoded);
}

#[test]
fn hieka_table() {
    // [Messages C.2.1.1.3.5] format, period and booked M; the format is one
    // of 1, 2, 3.
    let no_booked = b"HIEKA:5:5:3+1+20261101:20261130'";
    missing::<HiekaV5>(&[(no_booked, "booked"), (b"HIEKA:5:5:3+1'", "period")]);
    let wrong_format = wire(&[b"HIEKA:5:5:3+9+20261101:20261130++++", &bin(MT940), b"'"]);
    malformed::<HiekaV5>(&[(&wrong_format, "format")]);
}

#[test]
fn hiekas6_lists_formats_and_whether_receipts_are_needed() {
    // [Messages D "Parameter Kontoauszug" #2] Kontoauszugsnummer erlaubt,
    // Quittierung benötigt, Eingabe Anzahl Einträge erlaubt, Unterstützte
    // Kontoauszugsformate 1..9.
    let parameters = HiekasV6 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: StatementParameters {
            number_allowed: true,
            receipt_required: true,
            max_entries_allowed: false,
            formats: vec![StatementFormatCode::Mt940, StatementFormatCode::Printable],
        },
    };
    let bytes = b"HIEKAS:21:6:4+1+1+0+J:J:N:1:3'";
    assert_decodes(bytes, &parameters);
    assert_encodes(&parameters, 21, Some(4), bytes);
    missing::<HiekasV6>(&[(b"HIEKAS:21:6:4+1+1+0+J:J:N'", "parameters")]);
}

#[test]
fn hiekas_3_to_5_carry_the_parameter_group_of_version_6() {
    // [Messages C.2.1.1.3.3 to C.2.1.1.3.5 c)] "Parameter Kontoauszug" #2 in
    // every version, with literal bytes per version.
    let parameters = StatementParameters {
        number_allowed: true,
        receipt_required: false,
        max_entries_allowed: false,
        formats: vec![StatementFormatCode::Mt940],
    };
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    let p = parameters.clone();
    assert_decodes(
        b"HIEKAS:21:3:4+1+1+0+J:N:N:1'",
        &HiekasV3 { max_orders, min_signatures, security_class, parameters: p },
    );
    let p = parameters.clone();
    assert_decodes(
        b"HIEKAS:21:4:4+1+1+0+J:N:N:1'",
        &HiekasV4 { max_orders, min_signatures, security_class, parameters: p },
    );
    let v5 = HiekasV5 { max_orders, min_signatures, security_class, parameters };
    assert_decodes(b"HIEKAS:21:5:4+1+1+0+J:N:N:1'", &v5);
    assert_encodes(&v5, 21, Some(4), b"HIEKAS:21:5:4+1+1+0+J:N:N:1'");
}

#[test]
fn hieka4_carries_format_period_and_statement() {
    // [Messages C.2.1.1.3.4 b)] Kontoauszugsformat, Berichtszeitraum and
    // Gebuchte Umsätze M, the texts and the account holder O; no
    // Erstellungsdatum or numbering (from version 5 on).
    let statement = HiekaV4 {
        format: StatementFormatCode::Mt940,
        period: period(),
        booked: bytes(MT940),
        closing_info: None,
        terms: None,
        advertisement: None,
        iban: None,
        bic: None,
        name: None,
        name2: None,
        name_suffix: None,
        receipt_code: None,
    };
    let encoded = wire(&[b"HIEKA:5:4:3+1+20261101:20261130+", &bin(MT940), b"'"]);
    assert_decodes(&encoded, &statement);
    assert_encodes(&statement, 5, Some(3), &encoded);
    missing::<HiekaV4>(&[(b"HIEKA:5:4:3+1+20261101:20261130'", "booked")]);
}
