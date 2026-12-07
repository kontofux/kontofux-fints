//! [Formals B.4.1] `bin`, [B.4.2] `jn`, `ctr`, `cur`, and the identifier
//! formats: segment identifier, TAN method, element reference.

use kontofux_fints::types::{Currency, ElementRef, SegmentId, TanMethodId};
use kontofux_fints::v3::segment::element::{Bin, Country, Element, ElementError};
use kontofux_fints::v3::wire::RawValue;

use super::{decodes, encodes, refused, rejects};

#[test]
fn jn_is_upper_case_j_or_n() {
    // [Formals B.4.2] "Ja/Nein jn an 1, Format: J bzw. N (in Großbuchstaben)"
    decodes(b"J", true);
    decodes(b"N", false);
    rejects::<bool>(b"j", ElementError::UnknownCode);
    rejects::<bool>(b"JA", ElementError::UnknownCode);
    encodes(&true, b"J");
    encodes(&false, b"N");
}

#[test]
fn bin_takes_binary_data_only() {
    // [Formals B.4.1] bin; [H.1.4] the @len@ syntax.
    assert_eq!(Bin::<4>::decode(&RawValue::Binary(b"ab'+")), Ok(Bin::new(b"ab'+".to_vec()).unwrap()));
    assert_eq!(Bin::<4>::decode(&RawValue::Binary(b"abcde")), Err(ElementError::TooLong { max: 4 }));
    rejects::<Bin<4>>(b"ab", ElementError::ExpectedBinary);
    let value = Bin::<4>::new(b"ab".to_vec()).unwrap();
    assert_eq!(value.encode(), Ok(RawValue::Binary(b"ab")));
}

#[test]
fn ctr_is_three_digits() {
    // [Formals B.4.2] "Länderkennzeichen ctr dig 3, ISO 3166-1 numerisch":
    // fixed length, so leading zeros are written.
    decodes(b"280", Country::GERMANY);
    decodes(b"040", Country::new(40).unwrap());
    rejects::<Country>(b"28", ElementError::WrongLength { expected: 3 });
    rejects::<Country>(b"28a", ElementError::InvalidCharacter);
    encodes(&Country::new(40).unwrap(), b"040");
}

#[test]
fn cur_is_three_upper_case_letters() {
    // [Formals B.4.2] "Währung cur an 3, ISO 4217 in Großbuchstaben"
    decodes(b"EUR", Currency::EUR);
    rejects::<Currency>(b"eur", ElementError::InvalidCharacter);
    rejects::<Currency>(b"EU", ElementError::WrongLength { expected: 3 });
    encodes(&Currency::EUR, b"EUR");
}

#[test]
fn a_segment_identifier_is_upper_case_up_to_six() {
    // [Formals G "Segmentkopf"] Segmentkennung an ..6.
    decodes(b"HKTAN", SegmentId::from_static("HKTAN"));
    refused::<SegmentId>(b"hktan");
    refused::<SegmentId>(b"HKTANSX");
    encodes(&SegmentId::from_static("HIUPD"), b"HIUPD");
}

#[test]
fn a_tan_method_is_900_to_997_or_999() {
    // [PINTAN D "Sicherheitsfunktion, kodiert"]
    decodes(b"912", TanMethodId::new(912).unwrap());
    decodes(b"999", TanMethodId::ONE_STEP);
    refused::<TanMethodId>(b"998");
    refused::<TanMethodId>(b"899");
    encodes(&TanMethodId::new(946).unwrap(), b"946");
}

#[test]
fn an_element_reference_is_a_position_or_two() {
    // [Formals G "Bezugsdatenelement"] an ..7: "bei DE durch die Position, bei
    // GD durch die Position der DEG und die Position des GD (durch Komma
    // getrennt)".
    decodes(b"15", ElementRef { element: 15, group_element: None });
    decodes(b"3,2", ElementRef { element: 3, group_element: Some(2) });
    refused::<ElementRef>(b"x");
    refused::<ElementRef>(b"3,");
    refused::<ElementRef>(b"12345678");
    encodes(&ElementRef { element: 3, group_element: Some(2) }, b"3,2");
}
