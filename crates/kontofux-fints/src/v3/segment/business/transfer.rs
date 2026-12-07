//! SEPA-Einzelüberweisung: HKCCS and HICCSS in version 1
//! [Messages C.10.2.1].
//!
//! Version 1 is the only version of both segments in the 2022 document
//! [Messages E.1 "Übersicht der Segmente", no. 310, 311], so it is the only one
//! implemented.
//!
//! # The pain.001 document
//!
//! The order itself is a pain.001 document ("SEPA Überweisung Kunde-Bank",
//! a schema the bank lists in HISPAS), carried as transparent `bin` data
//! that the segment layer never reads or changes. The rules for its content
//! belong to whoever builds the document (the formats crate, DFÜ-Abkommen
//! Anlage 3), not to this codec:
//!
//! - In FinTS the document holds one Payment-Information block with exactly
//!   one transaction [Messages C.10.2]; `BatchBooking` need not be set and
//!   must not be `false` without an agreement with the bank.
//! - IBAN and BIC of [`HkccsV1::account`] equal `<DbtrAcct><IBAN>` and
//!   `<DbtrAgt><BIC>` of the document [Messages C.10.2.1 "Belegungsrichtlinien"].
//! - The mandatory `<ReqdExctnDt>` of a transfer that is not scheduled is
//!   `1999-01-01`; a bank rejects any other date with return code 9150
//!   ("Ausführungsdatum darf nicht belegt werden"), and a document imported
//!   from elsewhere must have its date replaced. A client offers no
//!   execution date input for such orders [Messages C.10.2.1]. The same rule
//!   holds for instant payments and batch transfers
//!   ([`instant`](super::instant), [`batch`](super::batch)); a scheduled
//!   transfer ([`scheduled`](super::scheduled)) carries its future date
//!   there instead.
//!
//! # The answer
//!
//! The bank answers without a data segment [Messages C.10.2.1
//! "Kreditinstitutsrückmeldung"]: the outcome is in HIRMS, for example 0010
//! (order accepted), 3070 with the bank's processing reference as parameter,
//! or 9150 for an execution date.
//!
//! HICCSS has no parameter group of its own ("Geschäftsvorfallsspezifische
//! Parameter existieren nicht"); its presence in the BPD says that the bank
//! offers the transaction.

use crate::types::{SegmentId, SepaDescriptor};
use crate::v3::segment::Family;
use crate::v3::segment::element::Bytes;
use crate::v3::segment::group::Kti;

crate::segment! {
    /// SEPA Einzelüberweisung, version 1: Messages C.10.2.1 "Kundenauftrag".
    pub struct HkccsV1: "HKCCS" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): the URN of the document's schema,
        /// one the bank lists in HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document.
        document: Bytes [M personal],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA Einzelüberweisung Parameter, version 1: Messages C.10.2.1
    /// "Bankparameterdaten". Only the elements of Formals D.6.
    HiccssV1: "HICCSS" version 1
}

/// HKCCS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkccs {
    /// Version 1.
    V1(HkccsV1),
}

impl Family for Hkccs {
    const ID: SegmentId = SegmentId::from_static("HKCCS");
    const IMPLEMENTED: &'static [u16] = &[1];
}

/// HICCSS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hiccss {
    /// Version 1.
    V1(HiccssV1),
}

impl Family for Hiccss {
    const ID: SegmentId = SegmentId::from_static("HICCSS");
    const IMPLEMENTED: &'static [u16] = &[1];
}
