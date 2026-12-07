//! What tolerant reading accepts from a bank and what strict reading still
//! refuses [ARCHITECTURE §14.1; docs/API.md §5.4].

use std::borrow::Cow;

use kontofux_fints::compat::DeviationKind;
use kontofux_fints::types::{Decimal, ElementRef, Iban, SegmentId};
use kontofux_fints::v3::segment::business::accounts::{HispaV3, HkspaV3};
use kontofux_fints::v3::segment::business::electronic::ReceiptState;
use kontofux_fints::v3::segment::business::electronic::overview::HikauV2;
use kontofux_fints::v3::segment::element::{An, Element, ElementError};
use kontofux_fints::v3::segment::pintan::HitansV6;
use kontofux_fints::v3::segment::{HirmsV2, SegmentError};
use kontofux_fints::v3::wire::{RawValue, SegmentHead, WireError, Writer};

use crate::support::segments::{decode, decode_tolerant};

fn kinds(deviations: &[kontofux_fints::compat::Deviation]) -> Vec<DeviationKind> {
    deviations.iter().map(|deviation| deviation.kind()).collect()
}

#[test]
fn an_unknown_code_value_is_read_as_other_tolerantly_and_refused_strictly() {
    // [Messages D "Quittungscode"] lists 0 to 2; a later value must not
    // make the overview unreadable (docs/API.md §5.4).
    let bytes = b"HIKAU:5:2:3+11+3+J'";
    let (decoded, deviations) = decode_tolerant::<HikauV2>(bytes);
    let receipt = decoded.expect("accepted tolerantly").segment.receipt;
    assert!(matches!(receipt, ReceiptState::Other(code) if code.as_str() == "3"), "{receipt:?}");
    assert_eq!(kinds(&deviations), [DeviationKind::UnknownCodeValue]);
    let strict = decode::<HikauV2>(bytes).unwrap_err();
    assert!(
        matches!(strict, SegmentError::Malformed { field: "receipt", cause: Some(ElementError::UnknownCode), .. }),
        "{strict:?}"
    );
}

#[test]
fn the_library_never_writes_an_other_code() {
    let (decoded, _) = decode_tolerant::<HikauV2>(b"HIKAU:5:2:3+11+3+J'");
    let receipt = decoded.unwrap().segment.receipt;
    assert_eq!(receipt.encode(), Err(ElementError::UnknownCode));
}

#[test]
fn a_broken_rule_in_a_banks_data_is_a_deviation() {
    // [Messages B.3.3] IBAN and BIC are empty when "Kontoverwendung SEPA" is
    // N; the account is usable all the same.
    let bytes = b"HISPA:5:3:3+N:DE89370400440532013000::1234567890::280:12345678'";
    let (decoded, deviations) = decode_tolerant::<HispaV3>(bytes);
    assert_eq!(decoded.expect("accepted tolerantly").segment.accounts.len(), 1);
    assert_eq!(kinds(&deviations), [DeviationKind::RuleViolated]);
    assert!(matches!(decode::<HispaV3>(bytes), Err(SegmentError::Malformed { field: "accounts", .. })));
}

#[test]
fn a_broken_rule_in_a_request_is_refused_also_tolerantly() {
    // The mock bank reads requests: what the customer sends must conform.
    let bytes = b"HKSPA:3:3+N:DE89370400440532013000::1234567890::280:12345678'";
    let (decoded, _) = decode_tolerant::<HkspaV3>(bytes);
    assert!(decoded.is_err());
}

#[test]
fn one_unusable_tan_method_is_left_out_and_the_others_are_read() {
    // [PINTAN D "Sicherheitsfunktion, kodiert"] 999 is no two-step method:
    // that method is unusable, the bank's other methods are not.
    let method =
        |function: &str| format!("{function}:2:HHD1.4:HHD:1.4:Smart-TAN optic:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N:1");
    let bytes = format!("HITANS:9:6:3+1+1+0+J:N:0:{}:{}'", method("999"), method("912"));
    let (decoded, deviations) = decode_tolerant::<HitansV6>(bytes.as_bytes());
    let methods = decoded.expect("accepted tolerantly").segment.parameters.methods;
    assert_eq!(methods.iter().map(|method| method.function.get()).collect::<Vec<_>>(), [912]);
    assert_eq!(kinds(&deviations), [DeviationKind::UnreadableEntry]);
    assert!(decode::<HitansV6>(bytes.as_bytes()).is_err(), "refused in strict mode");
}

#[test]
fn a_decode_error_names_position_and_cause() {
    // The second return code is not `dig 4`.
    let error = decode::<HirmsV2>(b"HIRMS:3:2:4+0020::ok+99x::bad'").unwrap_err();
    let at = Some(ElementRef { element: 3, group_element: Some(1) });
    assert!(matches!(error, SegmentError::Malformed { field: "feedback", at: found, cause: Some(_) } if found == at));
    assert!(error.to_string().contains("at 3,1"), "{error}");
}

#[test]
fn a_compressed_repetition_does_not_mask_the_real_error() {
    // The account at element 2 is malformed (a letter in the
    // country code); taking it for the end of the repetitions leaves an
    // excess element, but the error reported is that of the account.
    let (decoded, deviations) = decode_tolerant::<HkspaV3>(b"HKSPA:3:3+1234567890::2X0:12345678+20+7'");
    let error = decoded.unwrap_err();
    assert!(matches!(error, SegmentError::Malformed { field: "accounts", .. }), "{error:?}");
    assert!(deviations.is_empty(), "a failed segment leaves no deviations: {deviations:?}");
}

/// Reads `bytes` as one element of type `E`, tolerantly.
fn element_tolerant<E: Element>(bytes: &[u8]) -> Result<(E, Vec<DeviationKind>), ElementError> {
    let tolerated = E::decode_tolerant(&RawValue::Text(Cow::Borrowed(bytes)))?;
    let kinds = tolerated.deviations().collect();
    Ok((tolerated.into_value(), kinds))
}

#[test]
fn a_zero_amount_in_exponent_form_is_zero_tolerantly() {
    // A zero balance as `0E-9` (Deutsche Bank,
    // libfintx). Any other exponent form stays refused.
    let (zero, kinds) = element_tolerant::<Decimal>(b"0E-9").unwrap();
    assert_eq!((zero, kinds), (Decimal::ZERO, vec![DeviationKind::NonCanonicalNumber]));
    assert!(Decimal::decode(&RawValue::Text(Cow::Borrowed(b"0E-9"))).is_err(), "refused strictly");
    assert!(element_tolerant::<Decimal>(b"1E-9").is_err());
}

#[test]
fn decimals_are_equal_by_value() {
    // `decode(encode(x)) == x` for every amount.
    assert_eq!(Decimal::new(1000, 2).unwrap(), Decimal::new(10, 0).unwrap());
    assert_ne!(Decimal::new(1001, 2).unwrap(), Decimal::new(10, 0).unwrap());
}

#[test]
fn a_lower_case_iban_is_read_with_a_deviation_and_refused_strictly() {
    // The constructor normalises; reading names it.
    let (iban, kinds) = element_tolerant::<Iban>(b"de89370400440532013000").unwrap();
    assert_eq!((iban.as_str(), kinds), ("DE89370400440532013000", vec![DeviationKind::InvalidCharacter]));
    assert!(Iban::decode(&RawValue::Text(Cow::Borrowed(b"de89370400440532013000"))).is_err());
}

#[test]
fn a_binary_length_with_leading_zeros_is_a_deviation() {
    let (_, deviations) = crate::support::wire::parse(b"HKXYZ:1:1+@003@abc'").unwrap();
    assert_eq!(kinds(&deviations), [DeviationKind::NonCanonicalNumber]);
}

#[test]
fn text_with_leading_or_trailing_blanks_is_not_sent() {
    // [Formals B.4.1] "Alle Daten ... müssen um führende und nachfolgende
    // Leerzeichen gekürzt werden."
    assert!(An::<10>::new(" x").is_err() && An::<10>::new("x ").is_err());
    assert!(An::<10>::new("x y").is_ok());
}

#[test]
fn the_writer_refuses_a_head_its_parser_refuses() {
    // [Formals B.5.1] number, version and reference are `num ..3`.
    let head =
        |number, version, reference| SegmentHead { id: SegmentId::from_static("HKXYZ"), number, version, reference };
    for refused in [head(1000, 1, None), head(1, 1000, None), head(1, 1, Some(1000))] {
        assert_eq!(Writer::new().begin_segment(&refused), Err(WireError::Misuse), "{refused:?}");
    }
    assert!(Writer::new().begin_segment(&head(999, 999, Some(999))).is_ok());
}

#[test]
fn a_head_with_an_empty_reference_is_a_head_without_one() {
    // `HIRMG:2:2:+…` (libfintx). [Formals H.1.5] an
    // empty trailing element equals an omitted one: no deviation.
    let (message, deviations) = crate::support::wire::parse(b"HIRMG:2:2:+0010::ok'").unwrap();
    assert_eq!(message.segments().next().unwrap().head().reference, None);
    assert!(deviations.is_empty());
}
