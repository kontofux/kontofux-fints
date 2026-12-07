//! [Messages C.2.3.1.1.1] Kontoumsätze/Zeitraum camt: HKCAZ, HICAZ and
//! HICAZS in version 1; [Messages E.7] the examples of the specification.
//! The camt.052 documents are transparent binary data [Formals H.1.4].

use kontofux_fints::v3::segment::business::camt::{
    BookedCamt, CamtMessages, CamtStatementParameters, Hicaz, HicazV1, Hicazs, HicazsV1, Hkcaz, HkcazV1,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{CAMT_052, assert_value_round_trip, binary, bytes, date, descriptor, kti, segment_row};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// The older camt.052 schema of the examples in Messages E.7.
const CAMT_052_02: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02";

/// [`CAMT_052`] on the wire: `:` escaped [Formals H.1.3].
const CAMT_052_WIRE: &str = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.08";

/// A synthetic camt.052 document for one day, abridged like the examples of
/// Messages E.7 (`[......]` there).
fn document(day: &str, status: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Document xmlns=\"{CAMT_052}\"><BkToCstmrAcctRpt><Rpt>\
         <Id>{day}</Id><Ntry><Sts><Cd>{status}</Cd></Sts></Ntry></Rpt></BkToCstmrAcctRpt></Document>"
    )
    .into_bytes()
}

fn hkcaz() -> HkcazV1 {
    HkcazV1 {
        account: kti(),
        formats: CamtMessages(vec![descriptor(CAMT_052)]),
        all_accounts: false,
        from: Some(date(2026, 11, 1)),
        to: Some(date(2026, 11, 16)),
        max_entries: None,
        touchdown: None,
    }
}

fn hicazs(formats: Vec<&str>) -> HicazsV1 {
    HicazsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: CamtStatementParameters {
            retention_days: num(90),
            max_entries_allowed: true,
            all_accounts_allowed: false,
            formats: formats.into_iter().map(descriptor).collect(),
        },
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkcazV1>(), "HKCAZ", 1, Role::Request), // C.2.3.1.1.1
        (segment_row::<HicazV1>(), "HICAZ", 1, Role::Response), // C.2.3.1.1.1
        (segment_row::<HicazsV1>(), "HICAZS", 1, Role::Parameter), // C.2.3.1.1.1
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkcaz_example_of_e_7_1() {
    // [Messages E.7.1] "HKCAZ:3:1+DE06940594210000027227:TESTDETT421:::280:
    // +urn?:iso?:...:camt.052.001.02+N+20131101+20131116'", with the
    // synthetic IBAN and BIC (without the example's bank code-less `kik`),
    // camt.052.001.08 and the dates moved to 2026.
    let bytes = format!("HKCAZ:3:1+DE89370400440532013000:TESTDEFFXXX+{CAMT_052_WIRE}+N+20261101+20261116'");
    assert_decodes(bytes.as_bytes(), &hkcaz());
    assert_encodes(&hkcaz(), 3, None, bytes.as_bytes());
    let two = HkcazV1 { formats: CamtMessages(vec![descriptor(CAMT_052_02), descriptor(CAMT_052)]), ..hkcaz() };
    let wire =
        format!("HKCAZ:3:1+DE89370400440532013000:TESTDEFFXXX+{}:{CAMT_052_WIRE}+N'", CAMT_052_02.replace(':', "?:"));
    assert_encodes(&HkcazV1 { from: None, to: None, ..two }, 3, None, wire.as_bytes());
}

#[test]
fn hkcaz_table() {
    // [Messages C.2.3.1.1.1] kti M, Unterstützte camt-messages M (camt-
    // Descriptor an ..256 M ..99), Alle Konten jn M, Maximale Anzahl
    // Einträge num ..4 > 0 [Formals B.6.3].
    let head = "HKCAZ:3:1+DE89370400440532013000:TESTDEFFXXX";
    let case = |tail: &str| format!("{head}{tail}'").into_bytes();
    let (no_formats, no_flag) = (case("++N"), case(&format!("+{CAMT_052_WIRE}")));
    missing::<HkcazV1>(&[(&no_formats, "formats"), (&no_flag, "all_accounts"), (b"HKCAZ:3:1++u+N'", "account")]);
    let (date, zero) = (case(&format!("+{CAMT_052_WIRE}+N+20261131")), case(&format!("+{CAMT_052_WIRE}+N+++0")));
    let hundred = case(&format!("+{}+N", vec!["u"; 100].join(":")));
    malformed::<HkcazV1>(&[(&date, "from"), (&zero, "max_entries"), (&hundred, "formats")]);
    too_long::<HkcazV1>(&case(&format!("+{}+N", "u".repeat(257))));
}

#[test]
fn hkcaz_names_at_least_one_format_when_writing() {
    // [Messages C.2.3.1.1.1] "Es sind mindestens eine gültige camt.052
    // message laut Vorgabe der BPD einzustellen"; [Formals B.6.3] "Der Wert 0
    // ist nicht zulässig".
    assert_encode_fails(
        &HkcazV1 { formats: CamtMessages(vec![]), ..hkcaz() },
        EncodeError::Missing { field: "formats" },
    );
    assert_encode_fails(
        &HkcazV1 { max_entries: Some(num(0)), ..hkcaz() },
        EncodeError::Invalid { field: "max_entries" },
    );
}

fn hicaz_bytes() -> Vec<u8> {
    [
        format!("HICAZ:5:1:3+DE89370400440532013000:TESTDEFFXXX+{CAMT_052_WIRE}+").as_bytes(),
        &binary(&document("2026-12-01", "BOOK")),
        b":",
        &binary(&document("2026-12-02", "BOOK")),
        b"+",
        &binary(&document("2026-12-03", "PDNG")),
        b"'",
    ]
    .concat()
}

fn hicaz() -> HicazV1 {
    HicazV1 {
        account: kti(),
        descriptor: descriptor(CAMT_052),
        booked: BookedCamt(vec![bytes(&document("2026-12-01", "BOOK")), bytes(&document("2026-12-02", "BOOK"))]),
        pending: Some(bytes(&document("2026-12-03", "PDNG"))),
    }
}

#[test]
fn hicaz_carries_one_document_per_booking_day() {
    // [Messages E.7.1] HICAZ with two booked camt.052 documents in the group
    // "Gebuchte camt-Umsätze" and one pending; [Messages D "Gebuchte camt-
    // Umsätze"] "Jedes DE enthält je Buchungstag genau eine camt.052
    // message". Synthetic, abridged documents.
    assert_decodes(&hicaz_bytes(), &hicaz());
    assert_encodes(&hicaz(), 5, Some(3), &hicaz_bytes());
    assert_round_trip::<HicazV1>(&hicaz_bytes());
}

#[test]
fn hicaz_table() {
    // [Messages C.2.3.1.1.1] kti M, camt-Descriptor an ..256 M, Gebuchte
    // camt-Umsätze M (bin M n), Nicht gebuchte camt-Umsätze bin O.
    let head = "HICAZ:5:1:3+DE89370400440532013000:TESTDEFFXXX";
    let case = |tail: &str| format!("{head}{tail}'").into_bytes();
    let (no_descriptor, no_booked) = (case("++@2@<a"), case(&format!("+{CAMT_052_WIRE}")));
    missing::<HicazV1>(&[
        (&no_descriptor, "descriptor"),
        (&no_booked, "booked"),
        (b"HICAZ:5:1:3++u+@2@<a'", "account"),
    ]);
    let (text, pending) =
        (case(&format!("+{CAMT_052_WIRE}+<Document/>")), case(&format!("+{CAMT_052_WIRE}+@2@<a+<b/>")));
    malformed::<HicazV1>(&[(&text, "booked"), (&pending, "pending")]);
    assert_encode_fails(&HicazV1 { booked: BookedCamt(vec![]), ..hicaz() }, EncodeError::Missing { field: "booked" });
}

/// HICAZS with both camt.052 versions of the examples.
const HICAZS: &[u8] = b"HICAZS:20:1:4+1+1+0+90:J:N:urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.02:\
urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.08'";

#[test]
fn hicazs_lists_the_camt_formats() {
    // [Messages D "Parameter Kontoumsätze/Zeitraum camt"] Speicherzeitraum,
    // Eingabe Anzahl Einträge erlaubt, Alle Konten erlaubt, Unterstützte
    // camt-Datenformate an ..256 M ..99. Built from the table.
    assert_decodes(HICAZS, &hicazs(vec![CAMT_052_02, CAMT_052]));
    assert_encodes(&hicazs(vec![CAMT_052_02, CAMT_052]), 20, Some(4), HICAZS);
    assert_round_trip::<HicazsV1>(HICAZS);
}

#[test]
fn hicazs_table() {
    // [Messages D] every element of the parameter group is M; Speicherzeitraum
    // > 0.
    missing::<HicazsV1>(&[(b"HICAZS:20:1:4+1+1+0+90:J:N'", "parameters"), (b"HICAZS:20:1:4+1+1+0'", "parameters")]);
    malformed::<HicazsV1>(&[
        (b"HICAZS:20:1:4+1+1+0+0:J:N:u'", "parameters"),
        (b"HICAZS:20:1:4+1+1+0+90:J:X:u'", "parameters"),
        (b"HICAZS:20:1:4+1+4+0+90:J:N:u'", "min_signatures"),
    ]);
    assert_encode_fails(&hicazs(vec![]), EncodeError::Missing { field: "parameters" });
}

#[test]
fn generated_segments_round_trip() {
    // [ARCHITECTURE §17] decode(encode(x)) == x for HKCAZ, HICAZ and HICAZS;
    // descriptors with syntax characters, documents with arbitrary bytes.
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let formats = |generator: &mut Generator| {
            (0..1 + generator.below(3)).map(|_| descriptor(&generated::text(generator, 256))).collect::<Vec<_>>()
        };
        let request = HkcazV1 {
            account: generated::kti(generator),
            formats: CamtMessages(formats(generator)),
            all_accounts: generator.one_in(2),
            from: optional(generator, generated::day),
            to: optional(generator, generated::day),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let response = HicazV1 {
            account: generated::kti(generator),
            descriptor: descriptor(&generated::text(generator, 256)),
            booked: BookedCamt((0..1 + generator.below(3)).map(|_| generated::bytes(generator, 400)).collect()),
            pending: optional(generator, |generator| generated::bytes(generator, 400)),
        };
        assert_value_round_trip(&response, seed);
        let mut parameters = hicazs(vec![]);
        parameters.parameters.formats = formats(generator);
        assert_value_round_trip(&parameters, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [ARCHITECTURE §5.1] one variant per implemented version.
    assert_eq!((Hkcaz::ID, Hkcaz::IMPLEMENTED), (HkcazV1::ID, [1].as_slice()));
    assert_eq!((Hicaz::ID, Hicaz::IMPLEMENTED), (HicazV1::ID, [1].as_slice()));
    assert_eq!((Hicazs::ID, Hicazs::IMPLEMENTED), (HicazsV1::ID, [1].as_slice()));
}
