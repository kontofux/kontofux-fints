//! `v3::wire::Writer` with arbitrary values: whatever text
//! and binary values it writes, at whatever positions, its own parser reads
//! back the same values at the same positions, without a deviation.
#![no_main]

use kontofux_fints::compat::Deviations;
use kontofux_fints::types::SegmentId;
use kontofux_fints::v3::wire::{self, SegmentHead, Writer};
use kontofux_fints_fuzz::world::wire_limits;
use libfuzzer_sys::fuzz_target;

/// One value of the fuzz input: its position and bytes.
struct Value<'a> {
    /// A new data element (else the next group element of the current one).
    new_element: bool,
    binary: bool,
    bytes: &'a [u8],
}

/// Splits the input into values: a control byte (bit 0: new element, bit
/// 1: binary, bits 2 to 7: length) and that many bytes.
fn values(mut data: &[u8]) -> Vec<Value<'_>> {
    let mut values = Vec::new();
    while let Some((&control, rest)) = data.split_first() {
        let len = usize::from(control >> 2).min(rest.len());
        let (bytes, rest) = rest.split_at(len);
        values.push(Value { new_element: control & 1 == 1, binary: control & 2 == 2, bytes });
        data = rest;
    }
    values
}

fuzz_target!(|data: &[u8]| {
    let values: Vec<_> = values(data).into_iter().filter(|value| !value.bytes.is_empty()).collect();
    let mut writer = Writer::new();
    let head = SegmentHead { id: SegmentId::from_static("HKXYZ"), number: 1, version: 1, reference: None };
    writer.begin_segment(&head).expect("a valid head");
    let mut positions = Vec::new();
    let (mut element, mut group_element) = (1u16, 0u16);
    for (index, value) in values.iter().enumerate() {
        if index == 0 || value.new_element {
            writer.next_element().expect("an element");
            (element, group_element) = (element + 1, 1);
        } else {
            group_element += 1;
        }
        let written = if value.binary { writer.binary(value.bytes) } else { writer.text(value.bytes) };
        written.expect("a value in a segment");
        positions.push((element, group_element));
        if index >= 200 {
            break;
        }
    }
    writer.end_segment().expect("the segment ends");
    let bytes = writer.into_bytes();
    let mut deviations = Deviations::new();
    let message = wire::parse(&bytes, &wire_limits(), &mut deviations).expect("the writer's output parses");
    assert!(deviations.is_empty(), "the writer's output has deviations: {:?}", deviations.as_slice());
    let segment = message.segment(0).expect("one segment");
    for (value, (element, group_element)) in values.iter().zip(&positions) {
        let read = segment.ge(*element, *group_element).map(|read| read.as_bytes());
        assert_eq!(read, Some(value.bytes), "the value at {element}:{group_element}");
    }
});
