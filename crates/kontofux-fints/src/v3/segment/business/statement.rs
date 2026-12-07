//! Kontoumsätze/Zeitraum (SWIFT MT 940/942): HKKAZ, HIKAZ and HIKAZS in
//! versions 5, 6 and 7 (HBCI 2.2 VII.2.1.1; Messages C.2.1.1.1.1,
//! C.2.1.1.1.2).
//!
//! The statements travel as transparent binary data (`bin`): MT 940 for the
//! booked transactions, MT 942 for the pending ones, in the SWIFT character
//! set. This layer never interprets them; `kontofux-fints-formats` parses
//! them.
//!
//! # Versions
//!
//! Versions 6 (`ktv`) and 7 (`kti`, SEPA) are the ones the 2022 document
//! defines (RESEARCH R 25). Its version table (Messages E, "204
//! Kontoumsätze anfordern/Zeitraum") also lists 8, but no chapter defines a
//! version 8; it is not implemented until a published table exists.
//!
//! Version 5 is older than FinTS 3.0 (\[HBCI 2.2\] VII.2.1.1, 10.05.2000),
//! but comdirect and ING offer nothing newer and Sparkassen offer it with
//! version 4 only. Its request and answer have the elements
//! of version 6; HIKAZS 5 has no "Sicherheitsklasse" (\[HBCI 2.2\] IV.6,
//! example `HIKAZS:11:5:5+1+2+60:J:J'`).
//!
//! # Rules the codec enforces
//!
//! Maximale Anzahl Einträge is greater than 0 and Speicherzeitraum is
//! greater than 0 (Formals B.6.3, Messages D). The conditions that depend on
//! the BPD or the dialog (Maximale Anzahl Einträge only with "Eingabe Anzahl
//! Einträge erlaubt", Aufsetzpunkt only after a 3040 of the same dialog) are
//! the engine's.

use crate::types::{Date, SegmentId, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::{Kti, Ktv};

crate::group! {
    /// Parameter Kontoumsätze/Zeitraum, DEG version 2 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct StatementParameters {
        /// Speicherzeitraum (`num ..4`, M, > 0): for how many days back the
        /// bank keeps transactions.
        retention_days: Num<4> [M nonzero],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKKAZ may set
        /// "Maximale Anzahl Einträge".
        max_entries_allowed: bool [M],
        /// Alle Konten erlaubt (`jn`, M): whether HKKAZ may ask for all
        /// accounts.
        all_accounts_allowed: bool [M],
    }
}

crate::segment! {
    /// Kontoumsätze anfordern/Zeitraum, version 5: \[HBCI 2.2\] VII.2.1.1 a.
    /// The elements of version 6.
    pub struct HkkazV5: "HKKAZ" version 5, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Von Datum (`dat`, K).
        from: Option<Date> [O],
        /// Bis Datum (`dat`, K).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, K, > 0).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, K): only after the bank returned one.
        touchdown: Option<Touchdown> [C],
    }
}

impl From<HkkazV6> for HkkazV5 {
    /// The same elements in the older version.
    fn from(hkkaz: HkkazV6) -> Self {
        Self {
            account: hkkaz.account,
            all_accounts: hkkaz.all_accounts,
            from: hkkaz.from,
            to: hkkaz.to,
            max_entries: hkkaz.max_entries,
            touchdown: hkkaz.touchdown,
        }
    }
}

crate::segment! {
    /// Kontoumsätze anfordern/Zeitraum, version 6: Messages C.2.1.1.1.1.
    pub struct HkkazV6: "HKKAZ" version 6, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Von Datum (`dat`, O).
        from: Option<Date> [O],
        /// Bis Datum (`dat`, O).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Kontoumsätze anfordern/Zeitraum, version 7 (SEPA): Messages
    /// C.2.1.1.1.2.
    pub struct HkkazV7: "HKKAZ" version 7, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Von Datum (`dat`, O).
        from: Option<Date> [O],
        /// Bis Datum (`dat`, O).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Kontoumsätze rückmelden/Zeitraum, version 5: \[HBCI 2.2\] VII.2.1.1 b.
    pub struct HikazV5: "HIKAZ" version 5, Response {
        /// Gebuchte Umsätze (`bin ..`, M): MT 940.
        booked: Bytes [M personal],
        /// Nicht gebuchte Umsätze (`bin ..`, K): MT 942.
        pending: Option<Bytes> [O personal],
    }
}

crate::segment! {
    /// Kontoumsätze rückmelden/Zeitraum, version 6: Messages C.2.1.1.1.1.
    pub struct HikazV6: "HIKAZ" version 6, Response {
        /// Gebuchte Umsätze (`bin ..`, M): MT 940, one per booking day.
        booked: Bytes [M personal],
        /// Nicht gebuchte Umsätze (`bin ..`, O): MT 942.
        pending: Option<Bytes> [O personal],
    }
}

crate::segment! {
    /// Kontoumsätze rückmelden/Zeitraum, version 7: Messages C.2.1.1.1.2.
    pub struct HikazV7: "HIKAZ" version 7, Response {
        /// Gebuchte Umsätze (`bin ..`, M): MT 940 with the SEPA fields.
        booked: Bytes [M personal],
        /// Nicht gebuchte Umsätze (`bin ..`, O): MT 942.
        pending: Option<Bytes> [O personal],
    }
}

crate::segment! {
    /// Kontoumsätze/Zeitraum Parameter, version 5: \[HBCI 2.2\] VII.2.1.1 c,
    /// in the frame of HBCI 2.2 (IV.6) without "Sicherheitsklasse".
    pub struct HikazsV5: "HIKAZS" version 5, Parameter {
        /// Maximale Anzahl Aufträge (`num ..3`, M).
        max_orders: Num<3> [M],
        /// Anzahl Signaturen mindestens (`num 1`, M: 0 to 3).
        min_signatures: Num<1> [M range(0..=3)],
        /// Parameter Kontoumsätze/Zeitraum (M): the elements of DEG
        /// version 2.
        parameters: StatementParameters [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoumsätze/Zeitraum Parameter, version 6: Messages C.2.1.1.1.1.
    HikazsV6: "HIKAZS" version 6, StatementParameters
}

crate::v3::segment::parameters::parameter_segment! {
    /// Kontoumsätze/Zeitraum Parameter, version 7: Messages C.2.1.1.1.2.
    HikazsV7: "HIKAZS" version 7, StatementParameters
}

/// HKKAZ, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkkaz {
    /// Version 5 (\[HBCI 2.2\] VII.2.1.1).
    V5(HkkazV5),
    /// Version 6 (Messages C.2.1.1.1.1).
    V6(HkkazV6),
    /// Version 7 (Messages C.2.1.1.1.2).
    V7(HkkazV7),
}

impl Family for Hkkaz {
    const ID: SegmentId = SegmentId::from_static("HKKAZ");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7];
}

/// HIKAZ, all implemented versions: the answer has the version of the
/// request.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hikaz {
    /// Version 5.
    V5(HikazV5),
    /// Version 6.
    V6(HikazV6),
    /// Version 7.
    V7(HikazV7),
}

impl Family for Hikaz {
    const ID: SegmentId = SegmentId::from_static("HIKAZ");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7];
}

/// HIKAZS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hikazs {
    /// Version 5.
    V5(HikazsV5),
    /// Version 6.
    V6(HikazsV6),
    /// Version 7.
    V7(HikazsV7),
}

impl Family for Hikazs {
    const ID: SegmentId = SegmentId::from_static("HIKAZS");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7];
}
