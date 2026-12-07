//! Reading untrusted ISO 20022 documents: the safe, bounded XML reader the
//! camt and pain.002 readers share (feature `xml`).

mod node;
mod reader;
mod text;

pub(crate) use self::node::Node;
#[cfg(test)]
pub(crate) use self::reader::MAX_PROLOGUE_EVENTS;
pub(crate) use self::reader::{Reader, Root, Start};
pub(crate) use self::text::utf8;

use crate::diag::{DiagnosticKind, ReadError, Recorder};
use crate::iso20022::{Message, Schema};

/// Checks the root of a document against the schemas a reader supports:
/// another namespace, another message or a root that is not `Document` is
/// [`ReadError::NotRecognised`]; another version of a supported message is
/// [`ReadError::UnsupportedSchema`].
pub(crate) fn check_root(root: &Root, supported: &[Schema]) -> Result<Schema, ReadError> {
    let schema = root.schema.filter(|_| root.name == "Document").ok_or(ReadError::NotRecognised)?;
    let messages: Vec<Message> = supported.iter().map(|schema| schema.message()).collect();
    if !messages.contains(&schema.message()) {
        return Err(ReadError::NotRecognised);
    }
    if !supported.contains(&schema) {
        return Err(ReadError::UnsupportedSchema(schema.to_string()));
    }
    Ok(schema)
}

/// Reports the children of `node` that the schemas do not have (`known`),
/// at `path`.
pub(crate) fn report_unknown(node: &Node, known: &[&str], path: &str, recorder: &mut Recorder) {
    for name in node.unknown_children(known) {
        recorder.report(DiagnosticKind::UnknownField, Some(node.line), format!("{path}/{name}"));
    }
}
