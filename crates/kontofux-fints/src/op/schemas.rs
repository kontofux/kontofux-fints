//! Which SEPA schemas (pain.001, pain.008) an order accepts, and how a
//! document's schema is found among them.
//!
//! Which schemas an order accepts is the state's answer
//! ([`Capabilities::sepa_schemas`](crate::state::Capabilities::sepa_schemas)),
//! for the application that chooses the schema to write; the operations
//! check the document against the same rule before sending.
//!
//! Banks spell the same schema differently (`urn:iso:std:iso:20022:tech:xsd:
//! pain.001.001.09`, `pain.001.001.09.xsd`, `sepade:xsd:pain.001.001.09.xsd`),
//! also between `HISPAS` and a transaction's own list: schemas are compared
//! by message and version, and the order is sent under the spelling of the
//! list it was checked against.

use crate::error::{Error, NotOffered};
use crate::payload::SepaDocument;
use crate::types::{SegmentId, SepaDescriptor};

/// The bank's spelling of the document's schema among `accepted`, compared
/// by message and version; refused before sending if it is not there
/// [Messages C.10.2.1 "Erlaubtes Schema lt. HISPAS"]. A bank that lists no
/// schema accepts none.
pub(crate) fn checked(
    document: &SepaDocument,
    accepted: &[SepaDescriptor],
    segment: SegmentId,
) -> Result<SepaDescriptor, Error> {
    let found = accepted.iter().find(|descriptor| same_message(descriptor, document.descriptor()));
    found
        .cloned()
        .ok_or(Error::NotOffered(NotOffered::NotAllowed { segment, what: "a SEPA schema the bank does not accept" }))
}

/// Whether two descriptors name the same message and version, for example
/// `camt.052.001.08`, whatever URN prefix or `.xsd` suffix either spells.
pub(crate) fn same_message(one: &SepaDescriptor, other: &SepaDescriptor) -> bool {
    message_id(one.as_str()).eq_ignore_ascii_case(message_id(other.as_str()))
}

/// The last part of a descriptor: `camt.052.001.08` of
/// `urn:iso:std:iso:20022:tech:xsd:camt.052.001.08`.
fn message_id(descriptor: &str) -> &str {
    let last = descriptor.trim().rsplit([':', '/', ' ']).next().unwrap_or(descriptor);
    last.strip_suffix(".xsd").unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(text: &str) -> SepaDescriptor {
        SepaDescriptor::new(text).unwrap()
    }

    #[test]
    fn a_document_is_sent_under_the_banks_spelling_of_its_schema() {
        let urn = descriptor("urn:iso:std:iso:20022:tech:xsd:pain.001.001.09");
        let document = SepaDocument::new(urn, b"<Document/>".to_vec());
        let listed = [descriptor("sepade:xsd:pain.001.001.03.xsd"), descriptor("sepade:xsd:pain.001.001.09.xsd")];
        let segment = SegmentId::from_static("HKIPZ");
        assert_eq!(checked(&document, &listed, segment).unwrap(), listed[1]);
        let refused = checked(&document, &listed[..1], segment).unwrap_err();
        assert!(matches!(refused, Error::NotOffered(NotOffered::NotAllowed { .. })), "{refused:?}");
    }

    #[test]
    fn descriptors_are_compared_by_message_and_version_only() {
        let v08 = descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08");
        assert!(same_message(&v08, &descriptor("camt.052.001.08")));
        assert!(same_message(&v08, &descriptor("camt.052.001.08.xsd")));
        assert!(same_message(&v08, &descriptor("urn:iso:std:iso:20022:tech:xsd:CAMT.052.001.08")));
        assert!(!same_message(&v08, &descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.02")));
        assert!(!same_message(&v08, &descriptor("urn:iso:std:iso:20022:tech:xsd:camt.053.001.08")));
    }
}
