//! [Formals B.6.3] Abholauftrag: the touchdown point ("Aufsetzpunkt") and
//! "Maximale Anzahl Einträge" at segment level, for every read transaction.
//!
//! A bank that cuts its answer returns code 3040 with the touchdown point as
//! its parameter [Codes B.3]; the customer repeats the same request with it
//! [Formals B.6.3]. Whether a touchdown may be sent at all (only after a
//! 3040 of the same dialog) and whether "Maximale Anzahl Einträge" may be
//! set ("Eingabe Anzahl Einträge erlaubt" in the BPD) are rules of the
//! engine: they are checked by the golden exchanges, not here.

use std::fmt::Debug;

use kontofux_fints::feedback::{Class, Known, ReturnCode};
use kontofux_fints::types::Touchdown;
use kontofux_fints::v3::segment::Segment;
use kontofux_fints::v3::segment::admin::HirmsV2;
use kontofux_fints::v3::segment::business::accounts::HkspaV3;
use kontofux_fints::v3::segment::business::balance::{HisalsV8, HksalV8};
use kontofux_fints::v3::segment::business::camt::{CamtMessages, HicazsV1, HkcazV1};
use kontofux_fints::v3::segment::business::statement::{HikazsV7, HkkazV7};

use super::values::{CAMT_052, descriptor, kti, touchdown};
use crate::segments::{malformed, too_long};
use crate::support::segments::{assert_decodes, assert_encodes, decode, num};

/// The touchdown point of Messages E.7.2.
const POINT: &str = "0054-11-18-13.16.27.302113";

/// [Messages E.7.2] two of the four return codes of the cut answer: the
/// order was executed, and 3040 with the touchdown point as its parameter.
const CUT: &[u8] = b"HIRMS:4:2:3+0020::Der Auftrag wurde ausgef\xFChrt.\
+3040::Es liegen weitere Informationen vor.:0054-11-18-13.16.27.302113'";

/// [Messages E.7.2] the request repeated with the touchdown point: "HKCAZ:3:1
/// +DE76940593100001009554:TESTDETT310:::280:+urn?:...:camt.052.001.02
/// +N++++0054-11-18-13.16.27.302113'", with the synthetic IBAN and BIC and
/// camt.052.001.08.
const CONTINUED: &[u8] = b"HKCAZ:3:1+DE89370400440532013000:TESTDEFFXXX\
+urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.08+N++++0054-11-18-13.16.27.302113'";

fn hkcaz(touchdown: Option<Touchdown>) -> HkcazV1 {
    HkcazV1 {
        account: kti(),
        formats: CamtMessages(vec![descriptor(CAMT_052)]),
        all_accounts: false,
        from: None,
        to: None,
        max_entries: None,
        touchdown,
    }
}

#[test]
fn a_cut_answer_carries_the_touchdown_as_the_parameter_of_3040() {
    // [Formals B.6.3] "dem Kunden in der Antwortnachricht mit dem
    // Rückmeldungscode einen Aufsetzpunkt mitteilt"; [Codes B.3] 3040,
    // parameter "Aufsetzpunkt".
    let decoded = decode::<HirmsV2>(CUT).unwrap();
    let feedback: Vec<_> = decoded.segment.feedback(3).collect();
    let cut = feedback.iter().find(|feedback| feedback.code() == ReturnCode::TOUCHDOWN).unwrap();
    assert_eq!(cut.code().known(), Some(Known::Touchdown));
    assert_eq!(cut.code().class(), Class::Warning);
    assert_eq!(cut.parameters(), [POINT]);
}

#[test]
fn the_repeated_request_carries_the_touchdown_of_the_answer() {
    // [Formals B.6.3] "dass es denselben Abholauftrag unter Hinzufügung des
    // Aufsetzpunktes erneut schickt"; [Messages E.7.2].
    let decoded = decode::<HirmsV2>(CUT).unwrap();
    let parameter = &decoded.segment.feedback[1].parameters[0];
    let continued = hkcaz(Some(Touchdown::new(parameter.as_str()).unwrap()));
    assert_encodes(&continued, 3, None, CONTINUED);
    assert_decodes(CONTINUED, &continued);
}

/// The first request and its repetition encode alike but for the
/// touchdown point at its position.
fn assert_continues<S: Segment + Debug + PartialEq>(
    first: &S,
    repeated: &S,
    first_bytes: &[u8],
    repeated_bytes: &[u8],
) {
    assert_encodes(first, 3, None, first_bytes);
    assert_encodes(repeated, 3, None, repeated_bytes);
    assert_decodes(repeated_bytes, repeated);
}

#[test]
fn every_read_request_has_the_touchdown_in_its_last_element() {
    // [Messages C.2.1.2.3, C.2.1.1.1.2, C.10.1.5] Aufsetzpunkt an ..35 is the
    // last element; omitted elements before it keep their positions
    // [Formals H.1.5].
    let point = || Some(touchdown(POINT));
    let hksal = HksalV8 { account: kti(), all_accounts: false, max_entries: None, touchdown: None };
    assert_continues(
        &hksal,
        &HksalV8 { touchdown: point(), ..hksal.clone() },
        b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N'",
        b"HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N++0054-11-18-13.16.27.302113'",
    );
    let hkkaz =
        HkkazV7 { account: kti(), all_accounts: false, from: None, to: None, max_entries: None, touchdown: None };
    assert_continues(
        &hkkaz,
        &HkkazV7 { touchdown: point(), ..hkkaz.clone() },
        b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N'",
        b"HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N++++0054-11-18-13.16.27.302113'",
    );
    // [Formals H.1.2] the 999 positions of Kontoverbindung stay: the
    // touchdown is element 1002 (corrected from element 4).
    let hkspa = HkspaV3 { accounts: vec![], max_entries: None, touchdown: None };
    assert_continues(
        &hkspa,
        &HkspaV3 { touchdown: point(), ..hkspa.clone() },
        b"HKSPA:3:3'",
        format!("HKSPA:3:3{}0054-11-18-13.16.27.302113'", "+".repeat(1001)).as_bytes(),
    );
}

#[test]
fn a_touchdown_has_at_most_35_characters() {
    // [Messages D "Aufsetzpunkt"] an ..35.
    let long = "123456789012345678901234567890123456";
    let hksal = format!("HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N++{long}'");
    too_long::<HksalV8>(hksal.as_bytes());
    // A longer point the bank issued is echoed as received: only it
    // continues the answer [Formals B.6.3].
    let (read, _) = crate::support::segments::decode_tolerant::<HksalV8>(hksal.as_bytes());
    assert_encodes(&read.unwrap().segment, 3, None, hksal.as_bytes());
    too_long::<HkkazV7>(format!("HKKAZ:3:7+DE89370400440532013000:TESTDEFFXXX+N++++{long}'").as_bytes());
    let camt = format!("HKCAZ:3:1+DE89370400440532013000:TESTDEFFXXX+u+N++++{long}'");
    too_long::<HkcazV1>(camt.as_bytes());
}

#[test]
fn an_unknown_touchdown_is_an_error_of_the_order() {
    // [Formals B.6.3] "9210 Aufsetzpunkt unbekannt": a touchdown point that
    // the bank does not know (for example from another dialog) rejects the
    // order.
    let decoded = decode::<HirmsV2>(b"HIRMS:4:2:3+9210::Aufsetzpunkt unbekannt'").unwrap();
    let feedback: Vec<_> = decoded.segment.feedback(3).collect();
    assert_eq!((feedback[0].code().get(), feedback[0].code().class()), (9210, Class::Error));
}

#[test]
fn maximale_anzahl_eintraege_is_1_to_9999() {
    // [Formals B.6.3] "Der Wert 0 ist nicht zulässig"; [Messages D "Maximale
    // Anzahl Einträge"] num ..4.
    let request = |max: &str| format!("HKSAL:3:8+DE89370400440532013000:TESTDEFFXXX+N+{max}'").into_bytes();
    for (max, value) in [("1", 1), ("9999", 9999)] {
        let decoded = decode::<HksalV8>(&request(max)).unwrap().segment;
        assert_eq!(decoded.max_entries, Some(num(value)), "{max}");
    }
    malformed::<HksalV8>(&[
        (&request("0"), "max_entries"),
        (&request("10000"), "max_entries"),
        (&request("01"), "max_entries"),
    ]);
}

#[test]
fn the_parameters_say_whether_the_number_of_entries_may_be_limited() {
    // [Messages D "Eingabe Anzahl Einträge erlaubt"] jn: "Ist die Option
    // nicht zugelassen, gelten die syntaktischen Maximalwerte."
    let statement = decode::<HikazsV7>(b"HIKAZS:11:7:4+1+1+0+90:N:J'").unwrap().segment;
    let camt = decode::<HicazsV1>(b"HICAZS:20:1:4+1+1+0+90:N:J:u'").unwrap().segment;
    let balance = decode::<HisalsV8>(b"HISALS:13:8:4+1+1+0+N'").unwrap().segment;
    let flags = [
        statement.parameters.max_entries_allowed,
        camt.parameters.max_entries_allowed,
        balance.parameters.max_entries_allowed,
    ];
    assert_eq!(flags, [false; 3]);
    assert!(statement.parameters.all_accounts_allowed && camt.parameters.all_accounts_allowed);
}
