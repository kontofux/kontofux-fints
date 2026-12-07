//! SEPA-Kontoverbindung anfordern: HKSPA, HISPA and HISPAS in versions 1, 2
//! and 3 (Messages C.10.1.3 to C.10.1.5).
//!
//! HISPAS in the BPD says that the bank supports SEPA at all and lists the
//! SEPA data formats (pain messages) it accepts; HKSPA asks for IBAN and BIC
//! of some or all of the customer's accounts, HISPA answers with one `ktz`
//! per account. A bank marks an account that is no payment account with
//! "Kontoverwendung SEPA" = `N` (C.10.1.3).
//!
//! # Versions
//!
//! All three versions of the 2022 document are implemented (RESEARCH R 25):
//! version 1 is still offered by older bank systems, versions 2 and 3 add
//! paging (Maximale Anzahl Einträge, Aufsetzpunkt) and version 3 the
//! reserved purpose positions in HISPAS.
//!
//! # Repeated accounts followed by further elements
//!
//! In HKSPA 2 and 3 the repeated element "Kontoverbindung" (`ktv`, O,
//! ..999) is followed by "Maximale Anzahl Einträge" and "Aufsetzpunkt".
//! [Formals H.1.2] "Sonderfall: Mehrfach auftretende optionale
//! Datenstrukturen": inside a segment "dürfen keine Auslassungen von
//! Syntaxzeichen vorgenommen werden" (its example
//! `<Segmentkopf>+DE1+DE1++++DE2+DE2'` pads DE1 to its five positions). So
//! a request with a touchdown point and no account writes all 999
//! positions before it; the writer does exactly that. Reading accepts the
//! compressed form too (`compressible`), as banks send it. The library
//! sends a touchdown point only after the bank returned one, so the long
//! form goes out only to a bank that cut the list (no bank
//! is known to refuse it; a quirk is the place for one that does).
//!
//! # Response version
//!
//! The 2022 document labels HISPA "Version 1" in all three chapters (with
//! "Anzahl" 1, 2 and 3, which is evidently the version misplaced). This crate
//! answers each HKSPA version with the HISPA of the same version, as for
//! every other response (Formals B.7.4); the element table is identical.

use crate::types::{SegmentId, SepaDescriptor, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::Num;
use crate::v3::segment::group::{Ktv, Ktz};

crate::group! {
    /// Parameter SEPA-Kontoverbindung anfordern, DEG version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct SepaAccountParametersV1 {
        /// Einzelkontenabruf erlaubt (`jn`, M): whether HKSPA may name
        /// accounts; otherwise it asks for all accounts.
        single_accounts: bool [M],
        /// Nationale Kontoverbindung erlaubt (`jn`, M): whether a `kti` may use
        /// the national elements; with `N` only IBAN and BIC (Messages B.3.2).
        national_accounts: bool [M],
        /// Strukturierter Verwendungszweck erlaubt (`jn`, M).
        structured_purpose: bool [M],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 99): the pain
        /// messages the bank accepts, unless a transaction's own parameters name
        /// others (Messages D "Unterstützte SEPA-Datenformate").
        formats: Vec<SepaDescriptor> [O *99],
    }
}

crate::group! {
    /// Parameter SEPA-Kontoverbindung anfordern, DEG version 2 (Messages D):
    /// version 1 plus "Eingabe Anzahl Einträge erlaubt".
    #[derive(Clone, PartialEq, Eq)]
    pub struct SepaAccountParametersV2 {
        /// Einzelkontenabruf erlaubt (`jn`, M).
        single_accounts: bool [M],
        /// Nationale Kontoverbindung erlaubt (`jn`, M).
        national_accounts: bool [M],
        /// Strukturierter Verwendungszweck erlaubt (`jn`, M).
        structured_purpose: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKSPA may set
        /// "Maximale Anzahl Einträge".
        max_entries_allowed: bool [M],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 99).
        formats: Vec<SepaDescriptor> [O *99],
    }
}

crate::group! {
    /// Parameter SEPA-Kontoverbindung anfordern, DEG version 3 (Messages D):
    /// version 2 plus the reserved purpose positions.
    #[derive(Clone, PartialEq, Eq)]
    pub struct SepaAccountParametersV3 {
        /// Einzelkontenabruf erlaubt (`jn`, M).
        single_accounts: bool [M],
        /// Nationale Kontoverbindung erlaubt (`jn`, M).
        national_accounts: bool [M],
        /// Strukturierter Verwendungszweck erlaubt (`jn`, M).
        structured_purpose: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Anzahl reservierter Verwendungszweckstellen (`num ..2`, M): the
        /// characters at the end of the SEPA purpose the bank reserves for
        /// itself; at most 35 (Messages D).
        reserved_purpose_len: Num<2> [M range(0..=35)],
        /// Unterstützte SEPA-Datenformate (`an ..256`, O, up to 99).
        formats: Vec<SepaDescriptor> [O *99],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung anfordern, version 1: Messages C.10.1.3.
    pub struct HkspaV1: "HKSPA" version 1, Request {
        /// Kontoverbindung (`ktv`, O, up to 999): the accounts asked about;
        /// none asks for all accounts.
        accounts: Vec<Ktv> [O *999 personal compressible],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung anfordern, version 2: Messages C.10.1.4.
    pub struct HkspaV2: "HKSPA" version 2, Request {
        /// Kontoverbindung (`ktv`, O, up to 999).
        accounts: Vec<Ktv> [O *999 personal compressible],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung anfordern, version 3: Messages C.10.1.5.
    pub struct HkspaV3: "HKSPA" version 3, Request {
        /// Kontoverbindung (`ktv`, O, up to 999).
        accounts: Vec<Ktv> [O *999 personal compressible],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung rückmelden, version 1: Messages C.10.1.3.
    pub struct HispaV1: "HISPA" version 1, Response {
        /// SEPA-Kontoverbindung (`ktz`, O, up to 999).
        accounts: Vec<Ktz> [O *999 personal skippable],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung rückmelden, version 2: Messages C.10.1.4.
    pub struct HispaV2: "HISPA" version 2, Response {
        /// SEPA-Kontoverbindung (`ktz`, O, up to 999).
        accounts: Vec<Ktz> [O *999 personal skippable],
    }
}

crate::segment! {
    /// SEPA-Kontoverbindung rückmelden, version 3: Messages C.10.1.5.
    pub struct HispaV3: "HISPA" version 3, Response {
        /// SEPA-Kontoverbindung (`ktz`, O, up to 999).
        accounts: Vec<Ktz> [O *999 personal skippable],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Kontoverbindung anfordern, Parameter, version 1: Messages
    /// C.10.1.3.
    HispasV1: "HISPAS" version 1, SepaAccountParametersV1
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Kontoverbindung anfordern, Parameter, version 2: Messages
    /// C.10.1.4.
    HispasV2: "HISPAS" version 2, SepaAccountParametersV2
}

crate::v3::segment::parameters::parameter_segment! {
    /// SEPA-Kontoverbindung anfordern, Parameter, version 3: Messages
    /// C.10.1.5.
    HispasV3: "HISPAS" version 3, SepaAccountParametersV3
}

/// HKSPA, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hkspa {
    /// Version 1 (Messages C.10.1.3).
    V1(HkspaV1),
    /// Version 2 (Messages C.10.1.4).
    V2(HkspaV2),
    /// Version 3 (Messages C.10.1.5).
    V3(HkspaV3),
}

impl Family for Hkspa {
    const ID: SegmentId = SegmentId::from_static("HKSPA");
    const IMPLEMENTED: &'static [u16] = &[1, 2, 3];
}

/// HISPA, all implemented versions: the answer has the version of the
/// request.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hispa {
    /// Version 1.
    V1(HispaV1),
    /// Version 2.
    V2(HispaV2),
    /// Version 3.
    V3(HispaV3),
}

impl Family for Hispa {
    const ID: SegmentId = SegmentId::from_static("HISPA");
    const IMPLEMENTED: &'static [u16] = &[1, 2, 3];
}

/// HISPAS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hispas {
    /// Version 1.
    V1(HispasV1),
    /// Version 2.
    V2(HispasV2),
    /// Version 3.
    V3(HispasV3),
}

impl Family for Hispas {
    const ID: SegmentId = SegmentId::from_static("HISPAS");
    const IMPLEMENTED: &'static [u16] = &[1, 2, 3];
}
