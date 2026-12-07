//! Namensabgleich (Verification of Payee, VoP): [VOP C.10.7].
//!
//! | Module | Transaction | Segments | Source |
//! |---|---|---|---|
//! | [`check`] | Namensabgleich Prüfauftrag | HKVPP, HIVPP, HIVPPS | VOP C.10.7.1.1 |
//! | [`confirm`] | Namensabgleich Ausführungsauftrag | HKVPA, HIVPAS | VOP C.10.7.1.2 |
//! | [`opt_out`] | Namensabgleich Opt-Out | HKVOO, HIVOO, HIVOOS | VOP C.10.7.2 |
//!
//! # Flow with PIN/TAN (VOP E.8.1)
//!
//! 1. The customer sends HKVPP, the payment order (HKCCS, HKIPZ, HKCCM, …,
//!    as listed in [`CheckParameters::orders`]) and HKTAN (process 4, its
//!    Segmentkennung the payment order) in one message. HKVPP itself needs
//!    no TAN (VOP C.10.7.1.1).
//! 2. The bank answers with HIVPP: the result of a single payment in
//!    [`SingleResult`], or a payment status report (pain.002) for a batch,
//!    the notice text and, once the result is complete, the [`VopId`]. A
//!    large result is fetched with the touchdown mechanism: HKVPP alone
//!    with the [`PollingId`] and the touchdown of code 3040, until a HIVPP
//!    with VoP-ID arrives (VOP C.10.7.1.1 Belegungsrichtlinien, E.8.1
//!    item 6).
//! 3. The return codes steer the flow, not the result (VOP E.8.1 item 5):
//!    with code 3091 only the challenge is answered (HKTAN process 2); with
//!    code 3945 on HKTAN that HKTAN is void, and HKVPA with the VoP-ID, the
//!    same payment order and a new HKTAN follow.
//!
//! The opt-out (HKVOO) is for non-consumers and batches only
//! ([`BatchTransfer::without_payee_verification`](crate::op::BatchTransfer::without_payee_verification)).
//!
//! The engine runs the flow for every order the bank lists in HIVPPS
//! (`dialog::vop`, not public); the result reaches the application as a
//! payee challenge or with the TAN prompt and the receipt ([`crate::sca`]).

pub mod check;
pub mod confirm;
pub mod opt_out;

pub use self::check::{CheckParameters, HivppV1, HivppsV1, HkvppV1};
pub use self::confirm::{HivpasV1, HkvpaV1};
pub use self::opt_out::{HivooV1, HivoosV1, HkvooV1, OptOutParameters};

use crate::types::{Iban, SegmentId, SepaDescriptor};
use crate::v3::segment::element::{An, Bytes};
use crate::v3::segment::field::{Direction, Field, Reader, Violation};
use crate::v3::segment::{EncodeError, Family, SegmentError, SegmentWriter};

/// VOP-ID (VOP D, `bin ..`): the bank's identifier of the checked payment
/// order, a hash or a random value. The customer returns it unchanged in
/// HKVPA, including the filler `notprovided` a bank may send instead of an
/// identifier (VOP C.10.7, E.8.3.3).
pub type VopId = Bytes;

/// Polling-ID (VOP D, `bin ..`): the bank's identifier that, together with
/// a touchdown point, continues the delivery of a result in several HKVPP.
pub type PollingId = Bytes;

/// Aufklärungstext Autorisierung trotz Abweichung, Aufklärungstext Opt-Out
/// (VOP D, `an ..65535`): the bank's notice that the customer confirms with
/// HKVPA. It must be shown to the customer (VOP C.10.7.1.1). If the bank
/// parameter "Aufklärungstext strukturiert" is `J`, it may contain the
/// formatting tags `<br>`, `<p>`, `<b>`, `<i>`, `<u>`, `<ul>`, `<ol>`,
/// `<li>` and `<a href="…">`; otherwise it is plain text.
pub type Notice = An<65535>;

code_enum! {
    /// VOP-Prüfergebnis (VOP D, `code 4`): the ISO 20022 status of one
    /// payment after the check.
    ///
    /// VOP D writes the pending code `PDNG` in the table of the single result
    /// and in the coding of this element, as the ISO 20022 status list and
    /// DFÜ-Abkommen Anlage 3 do; the text of "Art der Lieferung Payment
    /// Status Report" spells it `PNDG`, which is not a value of this list.
    pub enum VopResult {
        /// Match: the name agrees with the payee's account.
        Match = "RCVC",
        /// No Match: the name does not agree.
        NoMatch = "RVNM",
        /// Close Match: the name agrees partly; the actual name is shown.
        CloseMatch = "RVMC",
        /// Not Applicable: the check was not possible (no payment account,
        /// timeout, payee's bank outside the EU).
        NotApplicable = "RVNA",
        /// Pending: the payee's bank has not answered yet; an intermediate
        /// state.
        Pending = "PDNG",
    }
}

code_enum! {
    /// Art der Lieferung Payment Status Report (VOP D, `code 1`): how a
    /// pain.002 is delivered with the touchdown mechanism.
    pub enum ReportDelivery {
        /// Schrittweise: each delivery holds only the transactions that were
        /// pending before and are not a match now; the client assembles the
        /// whole report.
        Stepwise = "S",
        /// Vollständig: each delivery holds everything so far; the last one
        /// is the whole report.
        Complete = "V",
    }
}

crate::group! {
    /// Unterstützte Payment Status Reports (Messages D, DEG version 1): the
    /// pain.002 schemas the customer product understands, 1 to 99 Payment Status
    /// Report Descriptors (`an ..256`), chosen from those of the bank's
    /// [`ReportFormats`].
    ///
    /// Wire form: one group element per URN, the colons of the URN escaped:
    /// `urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.002.001.10`.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ReportDescriptors(pub Vec<SepaDescriptor>) [M *99];
}

/// Unterstützte Payment Status Report Datenformate (Messages D, `an ..1024`):
/// the pain.002 schemas a bank offers. One data element; several URNs are
/// separated by `;`, and the whole element is at most 1024 characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportFormats(pub Vec<SepaDescriptor>);

#[cfg(test)]
impl crate::v3::segment::canary::Canary for ReportFormats {
    fn canary() -> Self {
        Self(crate::v3::segment::canary::Canary::canary())
    }
}

/// The longest list of report formats, separators included.
const REPORT_FORMATS_MAX: usize = 1024;

impl Field for ReportFormats {
    /// Read tolerantly like any `an` value; every URN must be one.
    fn read(reader: &mut Reader<'_, '_>) -> Result<Option<Self>, SegmentError> {
        let Some(list) = reader.element::<An<REPORT_FORMATS_MAX>>()? else {
            return Ok(None);
        };
        let formats: Result<Vec<_>, _> = list.as_str().split(';').map(SepaDescriptor::new).collect();
        formats.map(|formats| Some(Self(formats))).map_err(|_| reader.malformed())
    }

    /// An empty list is missing; a list longer than 1024 characters is
    /// refused.
    fn write(&self, writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        let field = writer.field_name();
        if self.0.is_empty() {
            return Err(EncodeError::Missing { field });
        }
        let list = self.0.iter().map(SepaDescriptor::as_str).collect::<Vec<_>>().join(";");
        let list = An::<REPORT_FORMATS_MAX>::new(&list)
            .map_err(|_| EncodeError::TooLong { field, max: REPORT_FORMATS_MAX })?;
        writer.element(&list)
    }

    fn skip(writer: &mut SegmentWriter<'_>) -> Result<(), EncodeError> {
        writer.skip()
    }
}

crate::group! {
    /// Ergebnis VOP-Prüfung Einzeltransaktion (VOP D, DEG version 1): the
    /// result of a single payment, which a bank may send instead of a pain.002.
    ///
    /// The conditional elements, enforced when writing (the first element in
    /// table order that breaks its rule is reported):
    ///
    /// | Element | Rule |
    /// |---|---|
    /// | Abweichender Empfängername | M if no other identification and the result is `RVMC`; N otherwise |
    /// | Anderes Identifikationsmerkmal | O if no actual name; N otherwise |
    /// | Grund RVNA | O if the result is `RVNA`; N otherwise |
    #[derive(Clone, PartialEq, Eq)]
    pub struct SingleResult, check = single_result_rules {
        /// IBAN Empfänger (`an ..34`, M): the payee's IBAN of the order.
        iban: Iban [M],
        /// IBAN-Zusatzinformationen (`an ..140`, O), for example a sub-account.
        iban_details: Option<An<140>> [O],
        /// Abweichender Empfängername (`an ..140`, C): the name the payee's bank
        /// has on record, shown with a close match.
        actual_name: Option<An<140>> [O],
        /// Anderes Identifikationsmerkmal (`an ..256`, C): the kind of another
        /// identifier that was checked instead of the name, for example `LEI`.
        other_identification: Option<An<256>> [O],
        /// VOP-Prüfergebnis (`code 4`, M).
        result: VopResult [M],
        /// Grund RVNA (`an ..256`, C): why the check was not possible.
        reason: Option<An<256>> [O],
    }
}

/// The rules of the table above, when writing; a bank's result is read as it
/// comes.
fn single_result_rules(result: &SingleResult, direction: Direction) -> Result<(), Violation> {
    if direction == Direction::Decode {
        return Ok(());
    }
    let close_match = result.result == VopResult::CloseMatch;
    match (result.actual_name.is_some(), result.other_identification.is_some()) {
        (false, false) if close_match => return Err(Violation::missing("actual_name")),
        (true, true) => return Err(Violation::not_allowed("actual_name")),
        (true, false) if !close_match => return Err(Violation::not_allowed("actual_name")),
        _ => {}
    }
    if result.reason.is_some() && result.result != VopResult::NotApplicable {
        return Err(Violation::not_allowed("reason"));
    }
    Ok(())
}

/// Declares the family enum of a segment that has one implemented version.
macro_rules! vop_family {
    ($($(#[$meta:meta])* $name:ident: $id:literal => $v1:ident;)+) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, PartialEq)]
            #[non_exhaustive]
            pub enum $name {
                /// Version 1.
                V1($v1),
            }

            impl Family for $name {
                const ID: SegmentId = SegmentId::from_static($id);
                const IMPLEMENTED: &'static [u16] = &[1];
            }
        )+
    };
}

vop_family! {
    /// HKVPP, all implemented versions.
    Hkvpp: "HKVPP" => HkvppV1;
    /// HIVPP, all implemented versions.
    Hivpp: "HIVPP" => HivppV1;
    /// HIVPPS, all implemented versions.
    Hivpps: "HIVPPS" => HivppsV1;
    /// HKVPA, all implemented versions.
    Hkvpa: "HKVPA" => HkvpaV1;
    /// HIVPAS, all implemented versions.
    Hivpas: "HIVPAS" => HivpasV1;
    /// HKVOO, all implemented versions.
    Hkvoo: "HKVOO" => HkvooV1;
    /// HIVOO, all implemented versions.
    Hivoo: "HIVOO" => HivooV1;
    /// HIVOOS, all implemented versions.
    Hivoos: "HIVOOS" => HivoosV1;
}
