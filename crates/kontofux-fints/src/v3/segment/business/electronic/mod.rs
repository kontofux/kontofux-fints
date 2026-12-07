//! The electronic statement ("Elektronischer Kontoauszug") and what belongs
//! to it: the statement in a bank-chosen format (HKEKA, Messages
//! C.2.1.1.3), as PDF (HKEKP, Messages C.2.5), as camt.053 (HKECA, Messages
//! C.2.3.1.2.1), the overview of the statements of an account (HKKAU,
//! Messages C.2.1.1.4) and the acknowledgement of receipt that a bank may
//! require for them (HKQTG, Messages C.9.4).
//!
//! | Module | Transaction | Segments (versions) |
//! |---|---|---|
//! | [`statement`] | Kontoauszug | HKEKA, HIEKA, HIEKAS (3, 4, 5, 6) |
//! | [`pdf`] | Kontoauszug PDF | HKEKP, HIEKP, HIEKPS (1, 2) |
//! | [`camt`] | Kontoauszug camt | HKECA, HIECA, HIECAS (1) |
//! | [`overview`] | Übersicht Kontoauszüge | HKKAU, HIKAU, HIKAUS (1, 2, 3) |
//! | [`receipt`] | Empfangsquittung | HKQTG, HIQTGS (1) |
//!
//! # Versions
//!
//! Every version the 2022 document defines and does not mark "Nicht mehr
//! zur Umsetzung empfohlen": HKEKA 1 and 2 are marked so and left out.
//!
//! # Rules the codec does not enforce
//!
//! The conditions that depend on the bank parameter data ("Kontoauszugs-
//! nummer erlaubt", "Eingabe Anzahl Einträge erlaubt", the formats the bank
//! lists) and the touchdown point after a 3040 of the same dialog are the
//! engine's. The rule "Kontoauszugsnummer and Dokumenten-ID not both"
//! (HKEKA 6, HIKAU 3) is the segment's check.
//!
//! The statement documents travel as transparent binary data; this layer
//! never interprets them. HIEKP version 1 carries the PDF base64 encoded
//! "entgegen der Festlegung im Data Dictionary", version 2 where the BPD
//! say so ("base64 kodiert" in HIEKPS 2) [Messages C.2.5]; decoding it is
//! the operation's ([`crate::op::ElectronicStatements`]).

pub mod camt;
pub mod overview;
pub mod pdf;
pub mod receipt;
pub mod statement;

use crate::types::Date;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::Violation;

code_enum! {
    /// Kontoauszugsformat, element version 3 (Messages D): the format of
    /// an HIEKA statement. A printable format is not to be interpreted, only
    /// shown or printed.
    pub enum StatementFormatCode {
        /// S.W.I.F.T. MT 940.
        Mt940 = "1",
        /// ISO 8583.
        Iso8583 = "2",
        /// Druckaufbereitetes Dateiformat (e.g. PDF).
        Printable = "3",
    }
}

code_enum! {
    /// Quittierung, element version 1 (Messages D): whether a statement was
    /// acknowledged.
    pub enum ReceiptState {
        /// Nicht notwendig: no acknowledgement needed.
        NotNeeded = "0",
        /// Quittiert: acknowledged.
        Acknowledged = "1",
        /// Quittung offen: fetched, not acknowledged yet.
        Open = "2",
    }
}

crate::group! {
    /// Berichtszeitraum, DEG version 2 (Messages D): the period a statement
    /// covers; the end may be absent.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ReportPeriod {
        /// Startdatum (`dat`, M).
        start: Date [M],
        /// Endedatum (`dat`, O).
        end: Option<Date> [O],
    }
}

crate::group! {
    /// Parameter Kontoauszug, DEG version 2 (Messages D): HIEKAS 3 to 6.
    #[derive(Clone, PartialEq, Eq)]
    pub struct StatementParameters {
        /// Kontoauszugsnummer erlaubt (`jn`, M): historic statements may be
        /// asked for by number.
        number_allowed: bool [M],
        /// Quittierung benötigt (`jn`, M): the customer acknowledges every
        /// statement received (HKQTG).
        receipt_required: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Unterstützte Kontoauszugsformate (`code 1`, M, 1 to 9).
        formats: Vec<StatementFormatCode> [M *9],
    }
}

/// Kontoauszugsnummer (`num ..5`, Messages D, > 0).
pub type StatementNumber = Num<5>;

/// Kontoauszugsjahr (`num 4`, Messages D).
pub type StatementYear = Num<4>;

/// Dokumenten-ID (`an ..256`, Messages D): an alternative to the
/// statement number from HKEKA 6 and HIKAU 3 on.
pub type DocumentId = An<256>;

/// The rule of HKEKA 6 and HIKAU 3 for statement number and Dokumenten-ID:
/// never both; with `one_required`, not neither either (the number is
/// reported missing).
fn number_or_document_id(
    number: Option<&StatementNumber>,
    document_id: Option<&DocumentId>,
    one_required: bool,
) -> Result<(), Violation> {
    match (number, document_id) {
        (Some(_), Some(_)) => Err(Violation::not_allowed("document_id")),
        (None, None) if one_required => Err(Violation::missing("number")),
        _ => Ok(()),
    }
}
