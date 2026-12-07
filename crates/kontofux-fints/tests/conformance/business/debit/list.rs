//! [Messages C.10.2.5.4.5, C.10.2.5.4.6] Bestand terminierter
//! SEPA-Einzellastschriften (HKDBS, HIDBS, HIDBSS, versions 1 and 2),
//! [Messages C.10.2.6.2.4, C.10.2.6.2.5] of SEPA-Firmeneinzellastschriften
//! (HKBBS, HIBBS, HIBBSS, versions 1 and 2), and [Messages C.10.3.2.2.4,
//! C.10.3.3.2.3] of the batches (HKDMB, HIDMB, HIDMBS; HKBMB, HIBMB, HIBMBS;
//! version 1).

use kontofux_fints::v3::segment::business::debit::list::{
    DebitListParametersV1, DebitListParametersV2, Hibbs, HibbsV1, HibbsV2, Hibbss, HibbssV1, HibbssV2, HibmbV1,
    HibmbsV1, Hidbs, HidbsV1, HidbsV2, Hidbss, HidbssV1, HidbssV2, HidmbV1, HidmbsV1, Hkbbs, HkbbsV1, HkbbsV2, HkbmbV1,
    Hkdbs, HkdbsV1, HkdbsV2, Hkdmb, HkdmbV1,
};
use kontofux_fints::v3::segment::business::instant::{CancellationCode, SepaOrderStatus};
use kontofux_fints::v3::segment::business::standing::SupportedPainMessages;
use kontofux_fints::v3::segment::{EncodeError, Family, Role};

use super::{debit_schema_wire, head, pain_008};
use crate::business::transfer::payments::{account_wire, assert_rows, pain_wire};
use crate::business::values::{date, eur, kti, pain, segment_row, touchdown};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

/// All pending debits of the account, read in pain.008.001.08.
const HKDBS: &[u8] = concat!("HKDBS:3:2+", account_wire!(), "+", debit_schema_wire!(), "'").as_bytes();

fn hkdbs() -> HkdbsV2 {
    HkdbsV2 {
        account: kti(),
        formats: SupportedPainMessages(vec![pain_008()]),
        from: None,
        until: None,
        max_entries: None,
        touchdown: None,
    }
}

/// A pending debit in version 2: deletable ("Delete"), changeable, "in
/// Terminierung".
const HIDBS_V2: &[u8] =
    concat!("HIDBS:4:2:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+DEBIT-0001+3+J+1'")
        .as_bytes();

fn hidbs_v2() -> HidbsV2 {
    HidbsV2 {
        account: kti(),
        descriptor: pain_008(),
        document: pain(),
        order_id: Some(an("DEBIT-0001")),
        cancellation: Some(CancellationCode::Delete),
        changeable: Some(true),
        status: Some(SepaOrderStatus::Scheduled),
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    assert_rows(&[
        (segment_row::<HkdbsV1>(), "HKDBS", 1, Role::Request),
        (segment_row::<HkdbsV2>(), "HKDBS", 2, Role::Request),
        (segment_row::<HidbsV1>(), "HIDBS", 1, Role::Response),
        (segment_row::<HidbsV2>(), "HIDBS", 2, Role::Response),
        (segment_row::<HidbssV1>(), "HIDBSS", 1, Role::Parameter),
        (segment_row::<HidbssV2>(), "HIDBSS", 2, Role::Parameter),
        (segment_row::<HkbbsV1>(), "HKBBS", 1, Role::Request),
        (segment_row::<HkbbsV2>(), "HKBBS", 2, Role::Request),
        (segment_row::<HibbsV1>(), "HIBBS", 1, Role::Response),
        (segment_row::<HibbsV2>(), "HIBBS", 2, Role::Response),
        (segment_row::<HibbssV1>(), "HIBBSS", 1, Role::Parameter),
        (segment_row::<HibbssV2>(), "HIBBSS", 2, Role::Parameter),
        (segment_row::<HkdmbV1>(), "HKDMB", 1, Role::Request),
        (segment_row::<HidmbV1>(), "HIDMB", 1, Role::Response),
        (segment_row::<HidmbsV1>(), "HIDMBS", 1, Role::Parameter),
        (segment_row::<HkbmbV1>(), "HKBMB", 1, Role::Request),
        (segment_row::<HibmbV1>(), "HIBMB", 1, Role::Response),
        (segment_row::<HibmbsV1>(), "HIBMBS", 1, Role::Parameter),
    ]);
    for versions in [
        Hkdbs::IMPLEMENTED,
        Hidbs::IMPLEMENTED,
        Hidbss::IMPLEMENTED,
        Hkbbs::IMPLEMENTED,
        Hibbs::IMPLEMENTED,
        Hibbss::IMPLEMENTED,
    ] {
        assert_eq!(versions, [1, 2]);
    }
    assert_eq!(Hkdmb::IMPLEMENTED, [1]);
}

#[test]
fn hkdbs_asks_for_all_pending_debits_in_the_schemas_the_client_reads() {
    // [Messages C.10.2.5.4.6] kti M, Unterstützte SEPA pain messages M; Von
    // and Bis Datum, Maximale Anzahl Einträge, Aufsetzpunkt C and left out
    // (trailing empty elements are cut [Formals H.1.5]).
    assert_encodes(&hkdbs(), 3, None, HKDBS);
    assert_decodes(HKDBS, &hkdbs());
    assert_round_trip::<HkdbsV2>(HKDBS);
}

#[test]
fn hkdbs_with_period_limit_and_touchdown() {
    // [Messages C.10.2.5.4.5] Von/Bis Datum dat, Maximale Anzahl Einträge
    // num ..4 > 0, Aufsetzpunkt an ..35.
    let request = HkdbsV1 {
        from: Some(date(2026, 12, 1)),
        until: Some(date(2026, 12, 31)),
        max_entries: Some(num(50)),
        touchdown: Some(touchdown("DBS-PAGE-2")),
        account: kti(),
        formats: SupportedPainMessages(vec![pain_008()]),
    };
    let wire = concat!("HKDBS:3:1+", account_wire!(), "+", debit_schema_wire!(), "+20261201+20261231+50+DBS-PAGE-2'");
    assert_encodes(&request, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &request);
    let zero = concat!("HKDBS:3:1+", account_wire!(), "+", debit_schema_wire!(), "+++0'");
    malformed::<HkdbsV1>(&[(zero.as_bytes(), "max_entries")]);
}

#[test]
fn hkbbs_has_the_elements_of_hkdbs() {
    // [Messages C.10.2.6.2.4, C.10.2.6.2.5]: the same table.
    let wire = concat!("HKBBS:3:2+", account_wire!(), "+", debit_schema_wire!(), "'");
    assert_round_trip::<HkbbsV2>(wire.as_bytes());
    assert_round_trip::<HkbbsV1>(wire.replace("HKBBS:3:2", "HKBBS:3:1").as_bytes());
    missing::<HkbbsV2>(&[(concat!("HKBBS:3:2+", account_wire!(), "'").as_bytes(), "formats")]);
}

#[test]
fn hidbs_version_1_lists_a_debit_with_id_and_what_may_be_done() {
    // [Messages C.10.2.5.4.5] HIDBS: kti, SEPA Descriptor, SEPA pain message
    // M; Auftragsidentifikation C; Auftrag löschbar, Auftrag änderbar O.
    let wire =
        concat!("HIDBS:4:1:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+DEBIT-0001+J+N'");
    let listed = HidbsV1 {
        account: kti(),
        descriptor: pain_008(),
        document: pain(),
        order_id: Some(an("DEBIT-0001")),
        deletable: Some(true),
        changeable: Some(false),
    };
    assert_decodes(wire.as_bytes(), &listed);
    assert_round_trip::<HibbsV1>(wire.replace("HIDBS:4:1", "HIBBS:4:1").as_bytes());
    let bare = concat!("HIDBS:4:1:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "'");
    assert_decodes(bare.as_bytes(), &HidbsV1 { order_id: None, deletable: None, changeable: None, ..listed });
}

#[test]
fn hidbs_version_2_lists_cancellation_code_and_state() {
    // [Messages C.10.2.5.4.6] SEPA-C-Code code O (1, 2, 3), Auftrag
    // änderbar jn O, Status SEPA-Auftrag code O (1 to 5).
    assert_decodes(HIDBS_V2, &hidbs_v2());
    assert_encodes(&hidbs_v2(), 4, Some(3), HIDBS_V2);
    assert_round_trip::<HibbsV2>(
        concat!("HIBBS:4:2:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+B-1+1++5'").as_bytes(),
    );
}

#[test]
fn hidbs_version_2_knows_only_the_first_element_versions() {
    // [Messages D] "SEPA-C-Code" element version 1 has 1 to 3 (4, Recall,
    // came with version 2); "Status SEPA-Auftrag" version 1 has 1 to 5.
    // HIDBS 2 names the restrictions "1, 2, 3" and "1, 2, 3, 4, 5".
    let recall = concat!("HIDBS:4:2:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+D-1+4'");
    let executed = concat!("HIDBS:4:2:3+", account_wire!(), "+", debit_schema_wire!(), "+", pain_wire!(), "+D-1+++7'");
    malformed::<HidbsV2>(&[(recall.as_bytes(), "cancellation"), (executed.as_bytes(), "status")]);
    let writing = HidbsV2 { cancellation: Some(CancellationCode::Recall), ..hidbs_v2() };
    assert_encode_fails(&writing, EncodeError::Invalid { field: "cancellation" });
}

#[test]
fn hidbs_table() {
    missing::<HidbsV2>(&[
        (concat!("HIDBS:4:2:3++", debit_schema_wire!(), "+", pain_wire!(), "'").as_bytes(), "account"),
        (concat!("HIDBS:4:2:3+", account_wire!(), "++", pain_wire!(), "'").as_bytes(), "descriptor"),
        (concat!("HIDBS:4:2:3+", account_wire!(), "+", debit_schema_wire!(), "'").as_bytes(), "document"),
    ]);
}

#[test]
fn the_list_parameters_say_whether_period_and_limit_may_be_given() {
    // [Messages D "Parameter Bestand terminierter SEPA-Einzellastschriften"]
    // version 1: Eingabe Anzahl Einträge erlaubt, Zeitraum möglich (jn M);
    // version 2: and Unterstützte SEPA-Datenformate O ..9.
    let (max_orders, min_signatures, security_class) = head();
    let v1 = HidbssV1 {
        max_orders,
        min_signatures,
        security_class,
        parameters: DebitListParametersV1 { max_entries_allowed: true, period_allowed: false },
    };
    assert_encodes(&v1, 23, Some(4), b"HIDBSS:23:1:4+1+1+0+J:N'");
    let v2 = HidbssV2 {
        max_orders,
        min_signatures,
        security_class,
        parameters: DebitListParametersV2 {
            max_entries_allowed: false,
            period_allowed: true,
            formats: vec![pain_008()],
        },
    };
    let wire = concat!("HIDBSS:23:2:4+1+1+0+N:J:", debit_schema_wire!(), "'");
    assert_encodes(&v2, 23, Some(4), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &v2);
    assert_round_trip::<HibbssV1>(b"HIBBSS:23:1:4+1+1+0+N:N'");
    assert_round_trip::<HibbssV2>(b"HIBBSS:23:2:4+1+1+0+N:N'");
    missing::<HidbssV1>(&[(b"HIDBSS:23:1:4+1+1+0+J'", "parameters")]);
}

#[test]
fn hkdmb_asks_for_the_pending_batches() {
    // [Messages C.10.3.2.2.4] kti M; Von/Bis Datum, Maximale Anzahl
    // Einträge, Aufsetzpunkt C; no schemas: the batches are listed by their
    // totals only.
    let request = HkdmbV1 { account: kti(), from: None, until: None, max_entries: None, touchdown: None };
    let wire = concat!("HKDMB:3:1+", account_wire!(), "'");
    assert_encodes(&request, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &request);
    assert_round_trip::<HkbmbV1>(concat!("HKBMB:3:1+", account_wire!(), "++++MB-2'").as_bytes());
}

#[test]
fn hidmb_lists_a_batch_by_its_totals() {
    // [Messages C.10.3.2.2.4] HIDMB: Auftragsidentifikation, kti,
    // Einreichungsdatum, Ausführungsdatum (<ReqdColltnDt>), Anzahl der
    // Aufträge num ..6 (<NbOfTxs>), Summe der Beträge btg (<CtrlSum>), all M.
    let wire = concat!("HIDMB:4:1:3+BATCH-0001+", account_wire!(), "+20261118+20261201+2+72,:EUR'");
    let listed = HidmbV1 {
        order_id: an("BATCH-0001"),
        account: kti(),
        submitted: date(2026, 11, 18),
        collection: date(2026, 12, 1),
        count: num(2),
        total: eur(72, 0),
    };
    assert_decodes(wire.as_bytes(), &listed);
    assert_encodes(&listed, 4, Some(3), wire.as_bytes());
    assert_round_trip::<HibmbV1>(wire.replace("HIDMB", "HIBMB").as_bytes());
    missing::<HidmbV1>(&[
        (concat!("HIDMB:4:1:3++", account_wire!(), "+20261118+20261201+2+72,:EUR'").as_bytes(), "order_id"),
        (concat!("HIDMB:4:1:3+BATCH-0001+", account_wire!(), "+20261118+20261201+2'").as_bytes(), "total"),
    ]);
    malformed::<HidmbV1>(&[(
        concat!("HIDMB:4:1:3+BATCH-0001+", account_wire!(), "+20261118+20261201+1234567+72,:EUR'").as_bytes(),
        "count",
    )]);
}

#[test]
fn the_batch_list_parameters_have_version_1_only() {
    // [Messages C.10.3.2.2.4, C.10.3.3.2.3] HIDMBS/HIBMBS version 1:
    // Eingabe Anzahl Einträge erlaubt, Zeitraum möglich.
    let (max_orders, min_signatures, security_class) = head();
    let parameters = HidmbsV1 {
        max_orders,
        min_signatures,
        security_class,
        parameters: DebitListParametersV1 { max_entries_allowed: false, period_allowed: true },
    };
    assert_encodes(&parameters, 24, Some(4), b"HIDMBS:24:1:4+1+1+0+N:J'");
    assert_round_trip::<HibmbsV1>(b"HIBMBS:24:1:4+1+1+0+N:J'");
}
