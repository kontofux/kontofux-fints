//! [Messages C.10.2.3.6] HKCDL and HICDLS version 1. There is no HICDL:
//! "Es werden keine Datensegmente zurückgemeldet."

use kontofux_fints::v3::segment::business::standing::{DeleteParameters, HicdlsV1, HkcdlV1};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{ACCOUNT, BINARY, ORDER, PAIN, borrowed, document, monthly, pain};
use crate::business::values::{date, kti};
use crate::segments::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

/// Built from the table: deletes at once (no Ausführungsdatum) an order
/// with an id, sending the order's data.
const HKCDL: &[u8] = concat!("HKCDL:3:1+", order!(), "++STO-0001+20260201:M:1:1'").as_bytes();

/// Built from the table: lead time 1 to 360 days, scheduled deletion
/// allowed, the order's data required.
const HICDLS: &[u8] = b"HICDLS:32:1:4+1+1+0+1:360:J:J'";

fn hkcdl() -> HkcdlV1 {
    HkcdlV1 {
        account: kti(),
        descriptor: Some(pain()),
        document: Some(document()),
        execution_date: None,
        order_id: Some(an("STO-0001")),
        details: monthly(),
    }
}

#[test]
fn hkcdl_deletes_an_order_at_once() {
    // [Messages C.10.2.3.6] the valid data of the order; without
    // Ausführungsdatum the deletion takes effect at once.
    assert_encodes(&hkcdl(), 3, None, HKCDL);
    assert_decodes(HKCDL, &hkcdl());
    assert_round_trip::<HkcdlV1>(HKCDL);
}

#[test]
fn hkcdl_scheduled_deletion_without_the_order_data() {
    // [Messages C.10.2.3.6] descriptor and document O when the bank does not
    // require them; Ausführungsdatum (`dat`) the first date the order no
    // longer runs; the empty elements keep their separators.
    let scheduled = HkcdlV1 { descriptor: None, document: None, execution_date: Some(date(2026, 3, 1)), ..hkcdl() };
    let bytes = format!("HKCDL:3:1+{ACCOUNT}+++20260301+STO-0001+20260201:M:1:1'");
    assert_encodes(&scheduled, 3, None, bytes.as_bytes());
    assert_decodes(bytes.as_bytes(), &scheduled);
}

#[test]
fn hkcdl_table() {
    // [Messages C.10.2.3.6] kti and details M; Ausführungsdatum `dat` (only
    // existing dates [Formals B.4.2]); the pain message `bin`.
    let missing_cases = [
        (format!("HKCDL:3:1++{PAIN}+{BINARY}++STO-0001+20260201:M:1:1'"), "account"),
        (format!("HKCDL:3:1+{ORDER}++STO-0001'"), "details"),
    ];
    missing::<HkcdlV1>(&borrowed(&missing_cases));
    let malformed_cases = [
        (format!("HKCDL:3:1+{ORDER}+20260230+STO-0001+20260201:M:1:1'"), "execution_date"),
        (format!("HKCDL:3:1+{ACCOUNT}+{PAIN}+abc++STO-0001+20260201:M:1:1'"), "document"),
        (format!("HKCDL:3:1+{ORDER}++STO-0001+20260201:M:1:0'"), "details"),
    ];
    malformed::<HkcdlV1>(&borrowed(&malformed_cases));
}

#[test]
fn hicdls_names_the_rules_of_deletion() {
    // [Messages D "Parameter SEPA-Dauerauftrag löschen"] Minimale and
    // Maximale Vorlaufzeit, Löschung terminierbar, Senden der Auftragsdaten
    // erforderlich, all M.
    let parameters = HicdlsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: DeleteParameters {
            min_lead_days: num(1),
            max_lead_days: num(360),
            scheduled_deletion: true,
            order_data_required: true,
        },
    };
    assert_decodes(HICDLS, &parameters);
    assert_encodes(&parameters, 32, Some(4), HICDLS);
    assert_round_trip::<HicdlsV1>(HICDLS);
}

#[test]
fn hicdls_table() {
    // [Messages D "Parameter SEPA-Dauerauftrag löschen"] all four elements
    // M; the flags `jn`; the lead times `num ..4`.
    missing::<HicdlsV1>(&[
        (b"HICDLS:32:1:4+1+1+0'", "parameters"),
        (b"HICDLS:32:1:4+1+1+0+1:360:J'", "parameters"),
        (b"HICDLS:32:1:4+1+1+0+:360:J:J'", "parameters"),
    ]);
    malformed::<HicdlsV1>(&[
        (b"HICDLS:32:1:4+1+1+0+1:360:X:J'", "parameters"),
        (b"HICDLS:32:1:4+1+1+0+1:036:J:J'", "parameters"),
    ]);
}
