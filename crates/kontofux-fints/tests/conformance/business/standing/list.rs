//! [Messages C.10.2.3.4] HKCDB, HICDB and HICDBS version 1, with the group
//! Aussetzung [Messages D].

use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::standing::{
    HicdbV1, HicdbsV1, HkcdbV1, ListParameters, SupportedPainMessages, Suspension, SuspensionEnd,
};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{ACCOUNT, BINARY, ORDER, PAIN, borrowed, document, monthly, pain};
use crate::business::values::{date, descriptor, eur, kti, touchdown};
use crate::segments::{malformed, missing, too_long};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// Built from the table: all orders of the account, the client reads
/// pain.001.001.09.
const HKCDB: &[u8] =
    b"HKCDB:3:1+DE89370400440532013000:TESTDEFFXXX+urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09'";

/// Built from the table: one order with its id, no suspension, changeable
/// and deletable but not suspendable.
const HICDB: &[u8] = concat!("HICDB:4:1:3+", order!(), "+STO-0001+20260201:M:1:1++J+N+J'").as_bytes();

const HICDBS: &[u8] = b"HICDBS:31:1:4+1+1+0+J'";

fn hkcdb() -> HkcdbV1 {
    HkcdbV1 {
        account: kti(),
        formats: SupportedPainMessages(vec![pain()]),
        order_id: None,
        max_entries: None,
        touchdown: None,
    }
}

fn hicdb() -> HicdbV1 {
    HicdbV1 {
        account: kti(),
        descriptor: pain(),
        document: document(),
        order_id: Some(an("STO-0001")),
        details: monthly(),
        suspension: None,
        changeable: Some(true),
        suspendable: Some(false),
        deletable: Some(true),
    }
}

/// HICDB of the order with Aussetzung `suspension` as on the wire.
fn hicdb_with(suspension: &str) -> String {
    format!("HICDB:4:1:3+{ORDER}+STO-0001+20260201:M:1:1+{suspension}'")
}

#[test]
fn hkcdb_asks_for_all_orders() {
    // [Messages C.10.2.3.4] without Auftragsidentifikation all orders of the
    // account; the empty end is cut [Formals H.1.5].
    assert_encodes(&hkcdb(), 3, None, HKCDB);
    assert_decodes(HKCDB, &hkcdb());
    assert_round_trip::<HkcdbV1>(HKCDB);
}

#[test]
fn hkcdb_pages_and_single_orders() {
    // [Messages C.10.2.3.4] Maximale Anzahl Einträge and Aufsetzpunkt
    // [Formals B.6.3]; an order id asks for that order only; several
    // schemas in one group.
    let page = HkcdbV1 { max_entries: Some(num(20)), touchdown: Some(touchdown("STO-0021")), ..hkcdb() };
    let next = format!("HKCDB:3:1+{ACCOUNT}+{PAIN}++20+STO-0021'");
    assert_encodes(&page, 3, None, next.as_bytes());
    let one = HkcdbV1 { order_id: Some(an("STO-0001")), ..hkcdb() };
    assert_encodes(&one, 3, None, format!("HKCDB:3:1+{ACCOUNT}+{PAIN}+STO-0001'").as_bytes());
    let older = descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.03");
    let both = HkcdbV1 { formats: SupportedPainMessages(vec![pain(), older]), ..hkcdb() };
    let bytes = format!("HKCDB:3:1+{ACCOUNT}+{PAIN}:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.03'");
    assert_decodes(bytes.as_bytes(), &both);
}

#[test]
fn hkcdb_table() {
    // [Messages C.10.2.3.4] kti and Unterstützte SEPA pain messages M;
    // Maximale Anzahl Einträge `num ..4`, `> 0`; Auftragsidentifikation
    // `an ..99`.
    let missing_cases = [(format!("HKCDB:3:1++{PAIN}'"), "account"), (format!("HKCDB:3:1+{ACCOUNT}'"), "formats")];
    missing::<HkcdbV1>(&borrowed(&missing_cases));
    let malformed_cases = [
        (format!("HKCDB:3:1+{ACCOUNT}+{PAIN}++0'"), "max_entries"),
        (format!("HKCDB:3:1+{ACCOUNT}+{PAIN}++x'"), "max_entries"),
    ];
    malformed::<HkcdbV1>(&borrowed(&malformed_cases));
    too_long::<HkcdbV1>(format!("HKCDB:3:1+{ACCOUNT}+{PAIN}+{}'", "9".repeat(100)).as_bytes());
    let zero = HkcdbV1 { max_entries: Some(num(0)), ..hkcdb() };
    assert_encode_fails(&zero, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hicdb_lists_one_order() {
    // [Messages C.10.2.3.4] the order as its next execution would be; no
    // Aussetzung (empty, keeps its separator); the three `jn` flags.
    assert_decodes(HICDB, &hicdb());
    assert_encodes(&hicdb(), 4, Some(3), HICDB);
    assert_round_trip::<HicdbV1>(HICDB);
}

#[test]
fn hicdb_order_without_id_or_flags() {
    // [Messages C.10.2.3.4] Auftragsidentifikation and the flags O; absent
    // flags mean `N` [Formals B.4.2] and stay absent.
    let bare = HicdbV1 { order_id: None, changeable: None, suspendable: None, deletable: None, ..hicdb() };
    let bytes = format!("HICDB:4:1:3+{ORDER}++20260201:M:1:1'");
    assert_decodes(bytes.as_bytes(), &bare);
    assert_round_trip::<HicdbV1>(bytes.as_bytes());
}

#[test]
fn hicdb_suspended_order() {
    // [Messages D "Aussetzung"] the example of the dictionary, moved to 2026:
    // Aussetzen von 1 July, bis 1 September, abweichender Betrag 200 EUR;
    // Anzahl Aussetzungen empty between them.
    let until = Suspension {
        yearly: false,
        from: Some(date(2026, 7, 1)),
        end: SuspensionEnd::Until(date(2026, 9, 1)),
        different_amount: Some(eur(200, 0)),
    };
    let bytes = hicdb_with("N:20260701:20260901::200,:EUR");
    let suspended =
        HicdbV1 { suspension: Some(until), changeable: None, suspendable: None, deletable: None, ..hicdb() };
    assert_decodes(bytes.as_bytes(), &suspended);
    assert_round_trip::<HicdbV1>(bytes.as_bytes());
    let count = Suspension { yearly: true, from: None, end: SuspensionEnd::Count(num(3)), different_amount: None };
    let bytes = hicdb_with("J:::3");
    let suspended = HicdbV1 { suspension: Some(count), ..suspended };
    assert_decodes(bytes.as_bytes(), &suspended);
    assert_round_trip::<HicdbV1>(bytes.as_bytes());
}

#[test]
fn hicdb_table() {
    // [Messages C.10.2.3.4] elements 2 to 4 and the details M; [Messages D
    // "Aussetzung"] jährlich wiederkehrend M, "Aussetzen bis" M without
    // "Anzahl Aussetzungen" and N with it; the flags `jn`.
    let tail = "+STO-0001+20260201:M:1:1'";
    let missing_cases = [
        (format!("HICDB:4:1:3++{PAIN}+{BINARY}{tail}"), "account"),
        (format!("HICDB:4:1:3+{ACCOUNT}++{BINARY}{tail}"), "descriptor"),
        (format!("HICDB:4:1:3+{ACCOUNT}+{PAIN}+{tail}"), "document"),
        (format!("HICDB:4:1:3+{ORDER}+STO-0001'"), "details"),
        (hicdb_with("N:20260701"), "suspension"),
        (hicdb_with(":20260701:20260901"), "suspension"),
    ];
    missing::<HicdbV1>(&borrowed(&missing_cases));
    let malformed_cases = [
        (hicdb_with("N:20260701:20260901:3"), "suspension"),
        (hicdb_with("N:20260701:20260931"), "suspension"),
        (format!("HICDB:4:1:3+{ORDER}+STO-0001+20260201:M:1:1++X'"), "changeable"),
        (format!("HICDB:4:1:3+{ORDER}+STO-0001+20260201:M:1:1+++J+X'"), "deletable"),
    ];
    malformed::<HicdbV1>(&borrowed(&malformed_cases));
    too_long::<HicdbV1>(format!("HICDB:4:1:3+{ORDER}+{}+20260201:M:1:1'", "9".repeat(100)).as_bytes());
}

#[test]
fn hicdbs_allows_a_maximum_of_entries() {
    // [Messages D "Parameter SEPA-Dauerauftragsbestand"] Eingabe Anzahl
    // Einträge erlaubt `jn`, M.
    let parameters = HicdbsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ListParameters { max_entries_allowed: true },
    };
    assert_decodes(HICDBS, &parameters);
    assert_encodes(&parameters, 31, Some(4), HICDBS);
    missing::<HicdbsV1>(&[(b"HICDBS:31:1:4+1+1+0'", "parameters"), (b"HICDBS:31:1:4+1++0+J'", "min_signatures")]);
    malformed::<HicdbsV1>(&[(b"HICDBS:31:1:4+1+1+0+X'", "parameters")]);
}
