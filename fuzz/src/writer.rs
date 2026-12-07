//! The strict serialiser of the core (`v3::wire::Writer`) with arbitrary
//! values: whatever text and binary values it writes, at whatever
//! positions, its own parser reads back the same values at the same
//! positions, without a deviation.
//!
//! The function is the fuzz target's body: it never panics on any input
//! except to report a broken invariant.

use kontofux_fints::compat::Deviations;
use kontofux_fints::types::SegmentId;
use kontofux_fints::v3::wire::{self, SegmentHead, Writer};

use crate::world::wire_limits;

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

/// `writer_text`: the values of `data` written into one segment and read
/// back.
pub fn writer_text(data: &[u8]) {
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
            // A position takes one value: a second one there is misuse.
            writer.next_group_element().expect("a group element");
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
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Control byte: `len` bytes follow, in a new element or the next
    /// group element, as text or binary.
    fn control(new_element: bool, binary: bool, len: u8) -> u8 {
        len << 2 | u8::from(binary) << 1 | u8::from(new_element)
    }

    #[test]
    fn the_input_is_split_into_positioned_values() {
        let data = [control(true, false, 2), b'a', b'b', control(false, true, 1), 0, control(true, true, 9), b'z'];
        let values = values(&data);
        let seen: Vec<_> = values.iter().map(|value| (value.new_element, value.binary, value.bytes)).collect();
        assert_eq!(seen, [(true, false, b"ab".as_slice()), (false, true, &[0]), (true, true, b"z")]);
    }

    #[test]
    fn a_second_value_of_a_group_is_written_at_the_next_group_element() {
        // Found by the fuzzer: a text value, then a binary one in the same
        // data element.
        writer_text(&[4, 0xFF, 0x0A, 0x60]);
        writer_text(&[control(true, false, 1), b'a', control(false, false, 1), b'b', control(false, true, 1), b'c']);
    }

    #[test]
    fn syntax_characters_and_binary_data_read_back() {
        let mut data = vec![control(true, false, 5)];
        data.extend_from_slice(b"+:'?@");
        data.extend_from_slice(&[control(true, true, 4), b'\'', 0x00, 0xFF, b'+']);
        data.extend_from_slice(&[control(false, false, 2), b'?', b'?']);
        writer_text(&data);
    }

    #[test]
    fn empty_input_and_empty_values_write_an_empty_segment() {
        writer_text(&[]);
        writer_text(&[control(true, false, 0), control(false, true, 0)]);
    }
}
