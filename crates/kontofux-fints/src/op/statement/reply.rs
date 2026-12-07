//! What a [`Statement`](super::Statement) page carries: the `HIKAZ` or
//! `HICAZ` that answers the request [Messages C.2.1.1.1, C.2.3.1.1.1].

use super::{Booked, StatementPage};
use crate::dialog::plan::AnswerCx;
use crate::error::{Error, ProtocolError};
use crate::payload::{Payload, PayloadFormat};
use crate::v3::segment::Segment;
use crate::v3::segment::business::camt::HicazV1;
use crate::v3::segment::business::statement::{HikazV5, HikazV6, HikazV7};
use crate::v3::segment::element::Bytes;

/// The page of the answer. No `HIKAZ` or `HICAZ` is an empty page only
/// where the bank says so with return code 3010 ("Es liegen keine Einträge
/// vor", [Codes B.3]); an answer without data segment and without 3010, or
/// with one in a version the library cannot read, is
/// [`ProtocolError::MissingSegment`]: "no transactions" is a fact the bank
/// has to state.
pub(super) fn page(answer: &mut AnswerCx<'_, '_>) -> Result<StatementPage, Error> {
    let camt = answer.responses::<HicazV1>()?;
    if !camt.is_empty() {
        return camt_page(camt);
    }
    let mut mt940: Vec<(Bytes, Option<Bytes>)> =
        answer.responses::<HikazV7>()?.into_iter().map(|hikaz| (hikaz.booked, hikaz.pending)).collect();
    mt940.extend(answer.responses::<HikazV6>()?.into_iter().map(|hikaz| (hikaz.booked, hikaz.pending)));
    mt940.extend(answer.responses::<HikazV5>()?.into_iter().map(|hikaz| (hikaz.booked, hikaz.pending)));
    if mt940.is_empty() {
        let unread = [HicazV1::ID, HikazV7::ID].into_iter().find(|id| answer.carries(*id));
        if let Some(id) = unread.or((!answer.says_no_entries()).then_some(HikazV7::ID)) {
            return Err(Error::Protocol(ProtocolError::MissingSegment(id)));
        }
    }
    Ok(mt940_page(mt940))
}

/// MT940 booked, MT942 pending. A request for one account gets one
/// `HIKAZ`; should a bank send several, their documents are joined in
/// order, which is what a reader of a SWIFT message stream expects.
fn mt940_page(segments: Vec<(Bytes, Option<Bytes>)>) -> StatementPage {
    if segments.is_empty() {
        return StatementPage::new(None, None);
    }
    let (booked, pending): (Vec<Bytes>, Vec<Option<Bytes>>) = segments.into_iter().unzip();
    let booked = Booked::Fragment(Payload::new(PayloadFormat::Mt940, joined(booked)));
    let pending: Vec<Bytes> = pending.into_iter().flatten().collect();
    let pending = (!pending.is_empty()).then(|| Payload::new(PayloadFormat::Mt942, joined(pending)));
    StatementPage::new(Some(booked), pending)
}

/// The bytes of `parts` in order, without copying a single part.
fn joined(parts: Vec<Bytes>) -> Vec<u8> {
    let mut parts = parts.into_iter();
    let mut bytes = parts.next().map(Bytes::into_bytes).unwrap_or_default();
    for part in parts {
        bytes.extend_from_slice(part.as_bytes());
    }
    bytes
}

/// camt.052: every booked document on its own, each under the descriptor
/// of its segment; the pending document. Complete XML documents cannot be
/// joined, so a page with pending documents in several `HICAZ` (which only
/// "Alle Konten" would justify) cannot be represented and is refused.
fn camt_page(segments: Vec<HicazV1>) -> Result<StatementPage, Error> {
    let mut documents = Vec::new();
    let mut pending = None;
    for hicaz in segments {
        let format = PayloadFormat::Sepa(hicaz.descriptor);
        documents
            .extend(hicaz.booked.0.into_iter().map(|document| Payload::new(format.clone(), document.into_bytes())));
        if let Some(document) = hicaz.pending {
            if pending.is_some() {
                return Err(Error::Protocol(ProtocolError::RepeatedSegment(HicazV1::ID)));
            }
            pending = Some(Payload::new(format, document.into_bytes()));
        }
    }
    Ok(StatementPage::new(Some(Booked::Documents(documents)), pending))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SepaDescriptor;
    use crate::v3::segment::business::camt::BookedCamt;
    use crate::v3::segment::group::Kti;

    fn bytes(text: &str) -> Bytes {
        Bytes::new(text.as_bytes().to_vec()).unwrap()
    }

    fn hicaz(booked: &[&str], pending: Option<&str>) -> HicazV1 {
        HicazV1 {
            account: Kti { iban: None, bic: None, number: None, subaccount: None, bank: None },
            descriptor: SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08").unwrap(),
            booked: BookedCamt(booked.iter().map(|text| bytes(text)).collect()),
            pending: pending.map(bytes),
        }
    }

    #[test]
    fn no_answer_segment_is_an_empty_page() {
        assert_eq!(mt940_page(Vec::new()), StatementPage::new(None, None));
    }

    #[test]
    fn mt940_segments_are_joined_and_their_pending_parts_kept_apart() {
        let page = mt940_page(vec![(bytes(":20:A"), None), (bytes(":20:B"), Some(bytes(":20:P")))]);
        let Some(Booked::Fragment(booked)) = page.booked else { panic!("{:?}", page.booked) };
        assert_eq!((booked.format(), booked.bytes()), (&PayloadFormat::Mt940, b":20:A:20:B".as_slice()));
        let pending = page.pending.unwrap();
        assert_eq!((pending.format(), pending.bytes()), (&PayloadFormat::Mt942, b":20:P".as_slice()));
    }

    #[test]
    fn camt_documents_stay_apart_under_their_descriptor() {
        let page = camt_page(vec![hicaz(&["<a/>", "<b/>"], Some("<p/>"))]).unwrap();
        let Some(Booked::Documents(documents)) = &page.booked else { panic!("{:?}", page.booked) };
        let texts: Vec<&[u8]> = documents.iter().map(Payload::bytes).collect();
        assert_eq!(texts, [b"<a/>", b"<b/>"]);
        assert!(matches!(documents[0].format(), PayloadFormat::Sepa(schema) if schema.as_str().ends_with("001.08")));
        assert_eq!(page.pending.map(Payload::into_bytes), Some(b"<p/>".to_vec()));
    }

    #[test]
    fn pending_camt_documents_in_two_segments_are_refused() {
        let segments = vec![hicaz(&["<a/>"], Some("<p/>")), hicaz(&["<b/>"], Some("<q/>"))];
        let refused = camt_page(segments).unwrap_err();
        assert!(
            matches!(refused, Error::Protocol(ProtocolError::RepeatedSegment(id)) if id == HicazV1::ID),
            "{refused:?}"
        );
    }
}
