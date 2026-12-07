//! [Formals B.5 to B.8] messages: head and tail, size, numbering, dialog id,
//! references and the encryption envelope: `kontofux_fints::v3::message`.

mod builder;
mod reader;
mod vectors;

use kontofux_fints::types::DialogId;
use kontofux_fints::v3::message::MessageHeader;
use kontofux_fints::v3::segment::admin::MessageReference;

use crate::support::segments::{dialog, num};

/// The head of a customer message.
fn customer_header(dialog_id: &str, number: u16) -> MessageHeader {
    MessageHeader { protocol: 300, dialog_id: dialog(dialog_id), number, reference: None }
}

/// The head of a bank message answering customer message `number`.
fn bank_header(dialog_id: &str, number: u16) -> MessageHeader {
    let reference = MessageReference { dialog_id: DialogId::new(dialog_id).unwrap(), number: num(u64::from(number)) };
    MessageHeader { protocol: 300, dialog_id: dialog(dialog_id), number, reference: Some(reference) }
}
