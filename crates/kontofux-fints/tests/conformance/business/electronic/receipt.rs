//! [Messages C.9.4] HKQTG and HIQTGS version 1.

use kontofux_fints::v3::segment::business::electronic::receipt::{HiqtgsV1, HkqtgV1};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::{RECEIPT_CODE, bin, wire};
use crate::business::values::bytes;
use crate::support::segments::{assert_decodes, assert_encodes, assert_round_trip, num};

#[test]
fn hkqtg_returns_the_receipt_code() {
    // [Messages C.9.4] Quittungscode `bin` C: "M: vom Kreditinstitut wurde
    // ein Quittungscode gesendet".
    let receipt = HkqtgV1 { receipt_code: Some(bytes(RECEIPT_CODE)) };
    let encoded = wire(&[b"HKQTG:4:1+", &bin(RECEIPT_CODE), b"'"]);
    assert_encodes(&receipt, 4, None, &encoded);
    assert_decodes(&encoded, &receipt);
    assert_round_trip::<HkqtgV1>(&encoded);
}

#[test]
fn hkqtg_without_a_code_is_the_segment_head() {
    // [Messages C.9.4] "N: sonst".
    let receipt = HkqtgV1 { receipt_code: None };
    assert_encodes(&receipt, 4, None, b"HKQTG:4:1'");
    assert_decodes(b"HKQTG:4:1'", &receipt);
}

#[test]
fn hiqtgs_has_no_parameters_of_its_own() {
    // [Messages C.9.4] "Geschäftsvorfallspezifische Parameter existieren
    // nicht."
    let parameters = HiqtgsV1 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None };
    assert_decodes(b"HIQTGS:24:1:4+1+1+0'", &parameters);
    assert_encodes(&parameters, 24, Some(4), b"HIQTGS:24:1:4+1+1+0'");
}
