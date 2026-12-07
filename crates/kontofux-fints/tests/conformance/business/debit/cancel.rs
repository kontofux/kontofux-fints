//! [Messages C.10.2.5.4.7] Löschung terminierter SEPA-Einzellastschriften
//! (HKDSL, HIDSLS), [Messages C.10.2.6.2.6] SEPA-Firmeneinzellastschrift
//! (HKBSL, HIBSLS), [Messages C.10.3.2.2.5] SEPA-Sammellastschriften (HKDML,
//! HIDMLS) and [Messages C.10.3.3.2.4] SEPA-Firmensammellastschriften
//! (HKBML, HIBMLS), version 1. No data segment answers ("Es werden keine
//! Datensegmente zurückgemeldet").

use kontofux_fints::v3::segment::business::debit::cancel::{
    CancelDebitParameters, HibmlsV1, HibslsV1, HidmlsV1, HidslsV1, HkbmlV1, HkbslV1, HkdmlV1, HkdslV1,
};
use kontofux_fints::v3::segment::{EncodeError, Role};

use super::{debit_schema_wire, head, pain_008};
use crate::business::transfer::payments::{account_wire, assert_rows, pain_wire};
use crate::business::values::{date, eur, kti, pain, segment_row};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

fn hkdsl(with_data: bool) -> HkdslV1 {
    HkdslV1 {
        account: kti(),
        descriptor: with_data.then(pain_008),
        document: with_data.then(pain),
        order_id: an("DEBIT-0001"),
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    assert_rows(&[
        (segment_row::<HkdslV1>(), "HKDSL", 1, Role::Request),
        (segment_row::<HidslsV1>(), "HIDSLS", 1, Role::Parameter),
        (segment_row::<HkbslV1>(), "HKBSL", 1, Role::Request),
        (segment_row::<HibslsV1>(), "HIBSLS", 1, Role::Parameter),
        (segment_row::<HkdmlV1>(), "HKDML", 1, Role::Request),
        (segment_row::<HidmlsV1>(), "HIDMLS", 1, Role::Parameter),
        (segment_row::<HkbmlV1>(), "HKBML", 1, Role::Request),
        (segment_row::<HibmlsV1>(), "HIBMLS", 1, Role::Parameter),
    ]);
}

#[test]
fn hkdsl_names_the_debit_by_its_order_id() {
    // [Messages C.10.2.5.4.7] kti M; SEPA Descriptor and SEPA pain message C
    // ("O: sonst"), left out with their positions; Auftragsidentifikation M.
    let wire = concat!("HKDSL:3:1+", account_wire!(), "+++DEBIT-0001'");
    assert_encodes(&hkdsl(false), 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &hkdsl(false));
}

#[test]
fn hkdsl_carries_the_debit_where_the_bank_requires_it() {
    // [Messages C.10.2.5.4.7] "M: „Senden der Auftragsdaten erforderlich“
    // (BPD) „J“": the descriptor and the document of the listing.
    let wire = concat!("HKDSL:3:1+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+DEBIT-0001'");
    assert_encodes(&hkdsl(true), 3, None, wire.as_bytes());
    assert_round_trip::<HkdslV1>(wire.as_bytes());
    assert_round_trip::<HkbslV1>(wire.replace("HKDSL", "HKBSL").as_bytes());
}

#[test]
fn descriptor_and_document_go_together() {
    // [Messages C.10.2.5.4.7] both elements share their condition; a
    // document without its schema cannot be read.
    let half = HkdslV1 { document: None, ..hkdsl(true) };
    assert_encode_fails(&half, EncodeError::Missing { field: "document" });
    let wire = concat!("HKDSL:3:1+", account_wire!(), "++", pain_wire!(), "+DEBIT-0001'");
    missing::<HkdslV1>(&[(wire.as_bytes(), "descriptor")]);
}

#[test]
fn hkdsl_table() {
    missing::<HkdslV1>(&[
        (concat!("HKDSL:3:1+", account_wire!(), "+++'").as_bytes(), "order_id"),
        (b"HKDSL:3:1++++DEBIT-0001'", "account"),
    ]);
    let long = format!("HKDSL:3:1+{}+++{}'", account_wire!(), "9".repeat(100));
    crate::segments::too_long::<HkbslV1>(long.replace("HKDSL", "HKBSL").as_bytes());
}

#[test]
fn hidsls_says_whether_the_order_data_must_be_sent() {
    // [Messages D "Parameter Löschung terminierter SEPA-Einzellastschrift"]:
    // Senden der Auftragsdaten erforderlich, jn M.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidslsV1 {
        max_orders,
        min_signatures,
        security_class,
        parameters: CancelDebitParameters { order_data_required: true },
    };
    assert_encodes(&parameters, 25, Some(4), b"HIDSLS:25:1:4+1+1+0+J'");
    assert_decodes(b"HIDSLS:25:1:4+1+1+0+J'", &parameters);
    assert_round_trip::<HibslsV1>(b"HIBSLS:25:1:4+1+1+0+N'");
    missing::<HidslsV1>(&[(b"HIDSLS:25:1:4+1+1+0'", "parameters")]);
    malformed::<HidslsV1>(&[(b"HIDSLS:25:1:4+1+1+0+j'", "parameters")]);
}

#[test]
fn hkdml_names_the_batch_with_the_data_of_its_listing() {
    // [Messages C.10.3.2.2.5] Auftragsidentifikation, kti,
    // Einreichungsdatum, Ausführungsdatum, Anzahl der Aufträge, Summe der
    // Beträge: all M, "um kreditinstitutsseitige Plausibilitätsprüfungen zu
    // ermöglichen".
    let order = HkdmlV1 {
        order_id: an("BATCH-0001"),
        account: kti(),
        submitted: date(2026, 11, 18),
        collection: date(2026, 12, 1),
        count: num(2),
        total: eur(72, 0),
    };
    let wire = concat!("HKDML:3:1+BATCH-0001+", account_wire!(), "+20261118+20261201+2+72,:EUR'");
    assert_encodes(&order, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &order);
    assert_round_trip::<HkbmlV1>(wire.replace("HKDML", "HKBML").as_bytes());
    missing::<HkdmlV1>(&[
        (concat!("HKDML:3:1+BATCH-0001+", account_wire!(), "++20261201+2+72,:EUR'").as_bytes(), "submitted"),
        (concat!("HKDML:3:1+BATCH-0001+", account_wire!(), "+20261118+20261201++72,:EUR'").as_bytes(), "count"),
    ]);
}

#[test]
fn the_batch_cancellation_has_no_parameters_of_its_own() {
    // [Messages C.10.3.2.2.5] "Geschäftsvorfallspezifische Parameter
    // existieren nicht": the D.6 elements only.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidmlsV1 { max_orders, min_signatures, security_class };
    assert_encodes(&parameters, 26, Some(4), b"HIDMLS:26:1:4+1+1+0'");
    assert_round_trip::<HibmlsV1>(b"HIBMLS:26:1:4+1+1+0'");
}
