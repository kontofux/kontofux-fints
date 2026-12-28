//! SEPA-Übertrag: transfers to accounts the bank keeps for the customer's
//! account as recipients [Messages C.10.2.8.2].
//!
//! Two transactions belong together: HKCUB, HICUB and HICUBS list the
//! accounts ("Bestand der möglichen Empfängerkonten abrufen"
//! [Messages C.10.2.8.2.1]), HKCUM and HICUMS transfer to one of them
//! ("SEPA-Überweisung auf ein Empfängerkonto" [Messages C.10.2.8.2.2]).
//! A bank that offers the second must offer the first, and the client has
//! to fetch the list before a transfer: "Vor der Überweisung auf ein
//! Empfängerkonto hat eine Abholung des aktuellen Bestandes zu erfolgen".
//!
//! Version 1 is the only version of the five segments in the 2022 document
//! [Messages E.1, no. 31, 103, 104, 375, 376].
//!
//! # The pain.001 document
//!
//! As for a single transfer ([`transfer`](super::transfer)), with one rule
//! more: IBAN and BIC of `<CdtrAcct>` and `<CdtrAgt>` are those of an
//! account in HICUB. `<ReqdExctnDt>` is `1999-01-01`; the transaction has
//! no execution date, and a bank refuses another one with 9150.
//!
//! # The answer
//!
//! HKCUM is answered without a data segment: 0010 (accepted), 3070 with the
//! bank's processing reference, 9210 "Empfänger-IBAN ist kein
//! Empfängerkonto" for an account that is not in the list.

use super::debit::{family, parameters};
use super::instant::PurposeCodes;
use crate::types::{SepaDescriptor, Touchdown};
use crate::v3::segment::element::{An, Bytes, Num};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Angaben zu Empfängerkonten, version 1 [Messages D].
    #[derive(Clone, PartialEq, Eq)]
    pub struct RecipientDetails {
        /// Kontoverbindung international Empfänger (`kti`, M).
        account: Kti [M personal],
        /// Name 1 Empfänger (`an ..35`, C: M for an account at the same
        /// bank, O otherwise).
        name: Option<An<35>> [C personal],
        /// Name 2 Empfänger (`an ..35`, C: O with a Name 1, N otherwise).
        name_2: Option<An<35>> [C personal],
        /// Kontoart (`num ..2`, O): the kind of account, as in HIUPD.
        account_kind: Option<Num<2>> [O],
        /// Kontoproduktbezeichnung (`an ..30`, O).
        product_name: Option<An<30>> [O personal],
    }
}

crate::group! {
    /// Parameter Empfängerkontenbestand anfordern, version 1 [Messages D].
    ///
    /// Wire form: `J`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct RecipientListParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKCUB may set
        /// "Maximale Anzahl Einträge".
        max_entries_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter SEPA-Überweisung auf ein Empfängerkonto, version 1
    /// [Messages D].
    #[derive(Clone, PartialEq, Eq)]
    pub struct InternalTransferParameters: may_be_empty {
        /// Zulässige Purpose Codes (`an ..4096`, M here, O in the parameters
        /// of the instant payment): a bank that restricts none may leave the
        /// element out, which must not cost the user the transaction.
        purpose_codes: Option<PurposeCodes> [M tolerated],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 9): the pain
        /// schemas accepted for the transaction; HISPAS applies if empty.
        formats: Vec<SepaDescriptor> [O *9],
    }
}

crate::segment! {
    /// Bestand Empfängerkonten anfordern, version 1: Messages C.10.2.8.2.1
    /// "Kundenauftrag".
    pub struct HkcubV1: "HKCUB" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the account the
        /// transfers go from.
        account: Kti [M personal],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Empfängerkontenbestand rückmelden, version 1: Messages C.10.2.8.2.1
    /// "Kreditinstitutsrückmeldung". One segment with every account.
    pub struct HicubV1: "HICUB" version 1, Response {
        /// Kontoverbindung international (`kti`, M): the account asked
        /// about.
        account: Kti [M personal],
        /// Angaben zu Empfängerkonten (n): one per recipient. M in the table;
        /// a segment without one is read as a list without accounts, which
        /// a bank should say with 3010 and no segment.
        recipients: Vec<RecipientDetails> [O skippable],
    }
}

parameters! {
    /// Empfängerkontenbestand Parameter, version 1: Messages C.10.2.8.2.1
    /// "Bankparameterdaten".
    HicubsV1: "HICUBS" version 1, RecipientListParameters
}

crate::segment! {
    /// SEPA-Überweisung auf ein Empfängerkonto, version 1: Messages
    /// C.10.2.8.2.2 "Kundenauftrag".
    pub struct HkcumV1: "HKCUM" version 1, Request {
        /// Kontoverbindung international (`kti`, M): the ordering account,
        /// with the IBAN and BIC of the document.
        account: Kti [M personal],
        /// SEPA Descriptor (`an ..256`, M): a pain.001 schema of HICUMS or
        /// HISPAS.
        descriptor: SepaDescriptor [M],
        /// SEPA pain message (`bin ..`, M): the pain.001 document.
        document: Bytes [M personal],
    }
}

parameters! {
    /// SEPA-Überweisung auf ein Empfängerkonto Parameter, version 1:
    /// Messages C.10.2.8.2.2 "Bankparameterdaten".
    HicumsV1: "HICUMS" version 1, InternalTransferParameters
}

family! {
    /// HKCUB, all implemented versions.
    Hkcub: "HKCUB" { V1(HkcubV1) = 1 }
}

family! {
    /// HICUB, all implemented versions.
    Hicub: "HICUB" { V1(HicubV1) = 1 }
}

family! {
    /// HICUBS, all implemented versions.
    Hicubs: "HICUBS" { V1(HicubsV1) = 1 }
}

family! {
    /// HKCUM, all implemented versions.
    Hkcum: "HKCUM" { V1(HkcumV1) = 1 }
}

family! {
    /// HICUMS, all implemented versions.
    Hicums: "HICUMS" { V1(HicumsV1) = 1 }
}
