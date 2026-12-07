//! [Formals H.1.2] a repeated element keeps all its positions, also the
//! empty ones ("DE1+DE1++++DE2"). Banks may send the compressed form: fewer
//! repetitions, the next element right after the last one. Tolerant reading
//! accepts it where the value after the repetitions cannot be another
//! repetition and reports `CompressedRepetition` [ARCHITECTURE §14.1];
//! strict reading refuses it; writing stays canonical.

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::types::{ElementRef, SegmentId};
use kontofux_fints::v3::segment::HiupdV6;
use kontofux_fints::v3::segment::business::accounts::HkspaV3;
use kontofux_fints::v3::segment::element::An;

use crate::support::segments::{decode, decode_tolerant, encode};

/// [Formals E.3] HIUPD 6: "Erlaubte Geschäftsvorfälle" (O, 999) at
/// elements 11 to 1009, then "Erweiterung, kontobezogen" (an ..2048). Two
/// transactions, then the extension at element 13.
const COMPRESSED_HIUPD: &[u8] = b"HIUPD:6:6:4+1234567890::280:12345678+DE89370400440532013000+testuser+1+EUR+\
Erika Mustermann++Girokonto+T:1000,:EUR+HKSAL:1+HKSPA:1+Umsatzabfrage erlaubt'";

/// [Messages C.10.1.5] HKSPA 3: "Kontoverbindung" (O, 999) at elements 2 to
/// 1000, then "Maximale Anzahl Einträge" (num ..4). One account, then the
/// maximum at element 3.
const COMPRESSED_HKSPA: &[u8] = b"HKSPA:3:3+1234567890::280:12345678+20'";

#[test]
fn a_compressed_hiupd_keeps_its_transactions_and_its_extension() {
    let (decoded, deviations) = decode_tolerant::<HiupdV6>(COMPRESSED_HIUPD);
    let hiupd = decoded.expect("accepted tolerantly").segment;
    let transactions: Vec<_> = hiupd.transactions.iter().map(|transaction| transaction.segment).collect();
    assert_eq!(transactions, [SegmentId::from_static("HKSAL"), SegmentId::from_static("HKSPA")]);
    assert_eq!(hiupd.extension.as_ref().map(An::as_str), Some("Umsatzabfrage erlaubt"));
    let kinds: Vec<_> = deviations.iter().map(|deviation| (deviation.kind(), deviation.location().element())).collect();
    assert_eq!(kinds, [(DeviationKind::CompressedRepetition, Some(ElementRef { element: 13, group_element: None }))]);
}

#[test]
fn a_compressed_hiupd_is_refused_in_strict_mode() {
    assert!(decode::<HiupdV6>(COMPRESSED_HIUPD).is_err());
}

#[test]
fn a_compressed_hiupd_is_written_canonically() {
    // [Formals H.1.2] the 997 omitted repetitions keep their positions.
    let hiupd = decode_tolerant::<HiupdV6>(COMPRESSED_HIUPD).0.expect("accepted tolerantly").segment;
    let written = encode(&hiupd, 6, Some(4)).expect("encodes");
    let canonical = [
        &COMPRESSED_HIUPD[..COMPRESSED_HIUPD.len() - "Umsatzabfrage erlaubt'".len()],
        "+".repeat(997).as_bytes(),
        b"Umsatzabfrage erlaubt'",
    ]
    .concat();
    assert_eq!(written, canonical);
    assert_eq!(decode::<HiupdV6>(&written).expect("canonical is strict").segment, hiupd);
}

#[test]
fn a_compressed_hkspa_keeps_its_account_and_its_maximum() {
    let (decoded, deviations) = decode_tolerant::<HkspaV3>(COMPRESSED_HKSPA);
    let hkspa = decoded.expect("accepted tolerantly").segment;
    assert_eq!(hkspa.accounts.len(), 1);
    assert_eq!(hkspa.accounts[0].number.as_str(), "1234567890");
    assert_eq!(hkspa.max_entries.map(|max| max.get()), Some(20));
    assert_eq!(deviations.len(), 1);
    assert_eq!(deviations[0].kind(), DeviationKind::CompressedRepetition);
    assert!(decode::<HkspaV3>(COMPRESSED_HKSPA).is_err(), "refused in strict mode");
}

#[test]
fn a_value_that_can_be_a_repetition_is_read_as_one() {
    // Not compressed: the third value is another transaction, and nothing
    // is reported.
    let bytes = b"HIUPD:6:6:4+1234567890::280:12345678++testuser+++Erika Mustermann++++HKSAL:1+HKSPA:1+HKTAN:1'";
    let (decoded, deviations) = decode_tolerant::<HiupdV6>(bytes);
    let hiupd = decoded.expect("canonical").segment;
    assert_eq!((hiupd.transactions.len(), hiupd.extension), (3, None));
    assert!(deviations.is_empty());
}
