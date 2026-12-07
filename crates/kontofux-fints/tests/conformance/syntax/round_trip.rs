//! Round-trip properties of the wire layer [ARCHITECTURE §17]: for generated
//! segments `decode(encode(x)) == x`, and for canonical bytes
//! `encode(decode(b)) == b`. Values are generated deterministically with
//! syntax characters and binary data made frequent; a failure names its
//! seed.

use kontofux_fints::types::SegmentId;
use kontofux_fints::v3::wire::{RawMessage, SegmentHead, Writer};

use crate::support::generate::Generator;
use crate::support::wire::{Tree, Value, assert_wire_eq, parse_clean, show, tree};

const CASES: u64 = 300;
const IDS: &[&str] = &["HKXYZ", "HIXYZ", "HKTAN", "HIRMS", "HNVSD", "HIXYZS"];

/// A generated segment: its head and its data elements (head excluded), in
/// canonical form: no trailing empty element or group element.
struct Model {
    head: SegmentHead,
    elements: Tree,
}

fn value(generator: &mut Generator) -> Option<Value> {
    match generator.below(5) {
        0 => None,
        1 => {
            // At least one byte: whether `@0@` is a value is not specified.
            let mut bytes = generator.bytes(39);
            bytes.push(generator.next_u64() as u8);
            Some(Value::Binary(bytes))
        }
        _ => Some(Value::Text(generator.text(20))),
    }
}

fn canonical(mut positions: Vec<Option<Value>>) -> Vec<Option<Value>> {
    while positions.last().is_some_and(Option::is_none) {
        positions.pop();
    }
    positions
}

fn model(generator: &mut Generator, number: u16) -> Model {
    let id = SegmentId::from_static(IDS[generator.below(IDS.len())]);
    let reference = generator.one_in(2).then(|| 1 + generator.below(999) as u16);
    let head = SegmentHead { id, number, version: 1 + generator.below(999) as u16, reference };
    let mut elements: Tree = (0..generator.below(7))
        .map(|_| canonical((0..1 + generator.below(4)).map(|_| value(generator)).collect()))
        .collect();
    while elements.last().is_some_and(Vec::is_empty) {
        elements.pop();
    }
    Model { head, elements }
}

fn write(models: &[Model]) -> Vec<u8> {
    let mut writer = Writer::new();
    for model in models {
        writer.begin_segment(&model.head).unwrap();
        for element in &model.elements {
            writer.next_element().unwrap();
            for (index, position) in element.iter().enumerate() {
                if index > 0 {
                    writer.next_group_element().unwrap();
                }
                match position {
                    Some(Value::Text(text)) => writer.text(text).unwrap(),
                    Some(Value::Binary(bytes)) => writer.binary(bytes).unwrap(),
                    None => {}
                }
            }
        }
        writer.end_segment().unwrap();
    }
    writer.into_bytes()
}

fn read(message: &RawMessage<'_>) -> Vec<Model> {
    message.segments().map(|segment| Model { head: *segment.head(), elements: tree(&segment).split_off(1) }).collect()
}

#[test]
fn decoding_what_was_encoded_yields_the_same_segments() {
    for seed in 0..CASES {
        let mut generator = Generator::new(seed);
        let models: Vec<_> = (1..=1 + generator.below(4) as u16).map(|number| model(&mut generator, number)).collect();
        let bytes = write(&models);
        let message = parse_clean(&bytes);
        let decoded = read(&message);
        assert_eq!(decoded.len(), models.len(), "seed {seed}: {}", show(&bytes));
        for (decoded, model) in decoded.iter().zip(&models) {
            assert_eq!(decoded.head, model.head, "seed {seed}");
            assert_eq!(decoded.elements, model.elements, "seed {seed}: {}", show(&bytes));
        }
    }
}

#[test]
fn encoding_what_was_decoded_yields_the_same_bytes() {
    for seed in 0..CASES {
        let mut generator = Generator::new(seed.wrapping_mul(7919));
        let models: Vec<_> = (1..=1 + generator.below(4) as u16).map(|number| model(&mut generator, number)).collect();
        let canonical = write(&models);
        let message = parse_clean(&canonical);
        assert_wire_eq(&write(&read(&message)), &canonical);
    }
}

#[test]
fn untruncated_input_decodes_like_its_canonical_form() {
    // [Formals H.1.5] both forms are accepted; the writer produces the cut one.
    let input: &[u8] = b"HKXYZ:1:1+a:b::+c+++'HKXYZ:2:1+@2@'?::+'";
    let message = parse_clean(input);
    assert_wire_eq(&write(&read(&message)), b"HKXYZ:1:1+a:b+c'HKXYZ:2:1+@2@'?'");
}
