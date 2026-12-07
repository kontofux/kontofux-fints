//! Submitting a single direct debit: Terminierte SEPA-Einzellastschrift
//! einreichen (CORE: HKDSE, HIDSE, HIDSES) [Messages C.10.2.5.4.1,
//! C.10.2.5.4.2] and Terminierte SEPA-Firmeneinzellastschrift einreichen
//! (B2B: HKBSE, HIBSE, HIBSES) [Messages C.10.2.6.2.1, C.10.2.6.2.2], each
//! in versions 1 and 2.
//!
//! The order is the account, the schema and the pain.008 document, as for a
//! transfer ([`transfer`](super::super::transfer)); "IBAN und BIC müssen der
//! IBAN `<IBAN>` in CreditorAccount `<CdtrAcct>` bzw. der BIC `<BIC>` in
//! CreditorAgent `<CdtrAgt>` entsprechen". The document holds one payment
//! information block with exactly one transaction [Messages C.10.2].
//!
//! The versions differ in their parameters only:
//!
//! - version 1 ([`SequenceLeadTimes`]): minimum and maximum lead times for
//!   FNAL/RCUR and FRST/OOFF; the local instrument is `CORE` (HKDSE) or
//!   `B2B` (HKBSE) and nothing else;
//! - version 2 ([`DebitLeadTimes`]): the lead times coded per scheme and
//!   sequence type ([`lead`](super::lead)), the permitted purpose codes and
//!   the schemas of the transaction; "Es gelten die Vorgaben aus der BPD zu
//!   den unterstützten SEPA-Lastschriftarten zur Belegung des Feldes
//!   LocalInstrumentSEPACode".
//!
//! The answer names the order id if the bank has one at once (HIDSE,
//! HIBSE); codes such as 0010/0020 (accepted), 3030 (date moved to the next
//! business day), 9010 ("Keine Berechtigung für SEPA-Lastschriftverfahren")
//! or 9210 (lead time) are in HIRMS.

use super::{SequenceLeadTimes, confirmation, family, parameters};
use crate::types::SepaDescriptor;
use crate::v3::segment::element::{An, Bytes};
use crate::v3::segment::group::Kti;

/// Declares the request of a single direct debit in one version.
macro_rules! single_order {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kontoverbindung international (`kti`, M): the creditor's
                /// account, with the IBAN and BIC of the document.
                account: Kti [M personal],
                /// SEPA Descriptor (`an ..256`, M): a "SEPA Lastschrift
                /// Kunde-Bank" schema (pain.008) the bank lists in HISPAS.
                descriptor: SepaDescriptor [M],
                /// SEPA pain message (`bin ..`, M): the pain.008 document
                /// with one transaction.
                document: Bytes [M personal],
            }
        }
    };
}

crate::group! {
    /// The parameters of version 2 of the submission of single debits
    /// [Messages D "Parameter terminierter SEPA-Einzellastschrift
    /// einreichen", "Parameter terminierte SEPA-Firmeneinzellastschrift
    /// einreichen", version 2].
    ///
    /// Wire form: `0;1;2;120000;0;2;5;120000:0;0;90` (the semicolons are
    /// text, not syntax). The lead times are coded ([`lead`](super::lead)):
    /// for CORE with the scheme first (`0;1;2;120000`), for B2B without
    /// (`1;1;120000`).
    #[derive(Clone, PartialEq, Eq)]
    pub struct DebitLeadTimes {
        /// Minimale Vorlaufzeit SEPA-Lastschrift / -Firmenlastschrift
        /// (`an ..99`, M): coded, see [`lead::minimum`](super::lead::minimum).
        min_lead_times: An<99> [M],
        /// Maximale Vorlaufzeit SEPA-Lastschrift / -Firmenlastschrift
        /// (`an ..99`, M): coded, see [`lead::maximum`](super::lead::maximum).
        max_lead_times: An<99> [M],
        /// Zulässige Purpose Codes (`an ..4096`, O): ISO codes separated by
        /// semicolons.
        purpose_codes: Option<An<4096>> [O],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9): the
        /// schemas of this transaction; HISPAS applies if there are none.
        formats: Vec<SepaDescriptor> [O *9],
    }
}

single_order! {
    /// Terminierte SEPA-Einzellastschrift einreichen, version 1: Messages
    /// C.10.2.5.4.1 "Kundenauftrag". Local instrument `CORE` only.
    HkdseV1: "HKDSE" version 1
}

single_order! {
    /// Terminierte SEPA-Einzellastschrift einreichen, version 2: Messages
    /// C.10.2.5.4.2 "Kundenauftrag".
    HkdseV2: "HKDSE" version 2
}

confirmation! {
    /// Einreichung terminierter SEPA-Einzellastschrift bestätigen, version
    /// 1: Messages C.10.2.5.4.1 "Kreditinstitutsrückmeldung".
    HidseV1: "HIDSE" version 1
}

confirmation! {
    /// Einreichung terminierter SEPA-Einzellastschrift bestätigen, version
    /// 2: Messages C.10.2.5.4.2 "Kreditinstitutsrückmeldung".
    HidseV2: "HIDSE" version 2
}

parameters! {
    /// Terminierte SEPA-Einzellastschrift einreichen Parameter, version 1:
    /// Messages C.10.2.5.4.1 "Bankparameterdaten".
    HidsesV1: "HIDSES" version 1, SequenceLeadTimes
}

parameters! {
    /// Terminierte SEPA-Einzellastschrift einreichen Parameter, version 2:
    /// Messages C.10.2.5.4.2 "Bankparameterdaten".
    HidsesV2: "HIDSES" version 2, DebitLeadTimes
}

single_order! {
    /// Terminierte SEPA-Firmeneinzellastschrift einreichen, version 1:
    /// Messages C.10.2.6.2.1 "Kundenauftrag". Local instrument `B2B` only.
    HkbseV1: "HKBSE" version 1
}

single_order! {
    /// Terminierte SEPA-Firmeneinzellastschrift einreichen, version 2:
    /// Messages C.10.2.6.2.2 "Kundenauftrag". Local instrument `B2B` only.
    HkbseV2: "HKBSE" version 2
}

confirmation! {
    /// Einreichung terminierter SEPA-Firmeneinzellastschrift bestätigen,
    /// version 1: Messages C.10.2.6.2.1 "Kreditinstitutsrückmeldung".
    HibseV1: "HIBSE" version 1
}

confirmation! {
    /// Einreichung terminierter SEPA-Firmeneinzellastschrift bestätigen,
    /// version 2: Messages C.10.2.6.2.2 "Kreditinstitutsrückmeldung".
    HibseV2: "HIBSE" version 2
}

parameters! {
    /// Terminierte SEPA-Firmeneinzellastschrift einreichen Parameter,
    /// version 1: Messages C.10.2.6.2.1 "Bankparameterdaten".
    HibsesV1: "HIBSES" version 1, SequenceLeadTimes
}

parameters! {
    /// Terminierte SEPA-Firmeneinzellastschrift einreichen Parameter,
    /// version 2: Messages C.10.2.6.2.2 "Bankparameterdaten".
    HibsesV2: "HIBSES" version 2, DebitLeadTimes
}

family! {
    /// HKDSE, all implemented versions.
    Hkdse: "HKDSE" { V1(HkdseV1) = 1, V2(HkdseV2) = 2 }
}

family! {
    /// HIDSE, all implemented versions: the answer has the version of the
    /// request (Formals B.7.4).
    Hidse: "HIDSE" { V1(HidseV1) = 1, V2(HidseV2) = 2 }
}

family! {
    /// HIDSES, all implemented versions.
    Hidses: "HIDSES" { V1(HidsesV1) = 1, V2(HidsesV2) = 2 }
}

family! {
    /// HKBSE, all implemented versions.
    Hkbse: "HKBSE" { V1(HkbseV1) = 1, V2(HkbseV2) = 2 }
}

family! {
    /// HIBSE, all implemented versions.
    Hibse: "HIBSE" { V1(HibseV1) = 1, V2(HibseV2) = 2 }
}

family! {
    /// HIBSES, all implemented versions.
    Hibses: "HIBSES" { V1(HibsesV1) = 1, V2(HibsesV2) = 2 }
}
