//! [ARCHITECTURE §17] Round-trip property of HIVPP: `decode(encode(x)) == x`
//! for generated answers that respect the conditions of [VOP C.10.7.1.1]
//! and [VOP D], with binary ids, pain.002 bytes and texts full of syntax
//! characters.

use kontofux_fints::v3::segment::business::vop::{HivppV1, SingleResult, VopResult};
use kontofux_fints::v3::segment::element::An;

use super::{hivpp, pain002_descriptor, single, valid_until};
use crate::business::values::assert_value_round_trip;
use crate::business::values::generated::{an, bytes, optional, text};
use crate::support::generate::Generator;
use crate::support::segments::num;

const CASES: u64 = 200;

/// A single result that satisfies the conditions of [VOP D].
fn single_result(generator: &mut Generator) -> SingleResult {
    let result = generator.pick(VopResult::CODES).0;
    let mut generated = SingleResult { iban_details: optional(generator, an), ..single(result) };
    match result {
        VopResult::CloseMatch => generated.actual_name = Some(an(generator)),
        VopResult::NotApplicable => generated.reason = optional(generator, an),
        _ => generated.other_identification = optional(generator, an),
    }
    generated
}

/// A HIVPP that satisfies the conditions of [VOP C.10.7.1.1].
fn generated_hivpp(generator: &mut Generator) -> HivppV1 {
    let mut segment = HivppV1 { polling_id: optional(generator, |g| bytes(g, 16)), ..hivpp() };
    if generator.one_in(2) {
        segment.vop_id = Some(bytes(generator, 32));
        segment.vop_id_valid_until = generator.one_in(2).then(valid_until);
    }
    match generator.below(3) {
        0 => {
            segment.report_descriptor = Some(pain002_descriptor());
            segment.report = Some(bytes(generator, 200));
        }
        1 => segment.result = Some(single_result(generator)),
        _ => {}
    }
    segment.notice = optional(generator, |g| An::new(&text(g, 120)).unwrap());
    segment.wait = optional(generator, |g| num(g.below(10) as u64));
    segment
}

#[test]
fn hivpp_round_trips_generated_values() {
    for seed in 0..CASES {
        let segment = generated_hivpp(&mut Generator::new(seed));
        assert_value_round_trip(&segment, seed);
    }
}
