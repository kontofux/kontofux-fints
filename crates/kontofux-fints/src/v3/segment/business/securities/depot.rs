//! Depotaufstellung: HKWPD, HIWPD and HIWPDS in versions 5 and 6
//! (\[HBCI 2.2\] VII.4.3.1, [Messages C.4.3.1]).
//!
//! Version 5 is older than FinTS 3.0; comdirect, ING and Sparkassen offer it
//! (ING and Sparkassen instead of version 6). Its request and
//! parameters have the elements of version 6 (Kursqualität as `num 1` with
//! the same codes); HIWPDS 5 has no "Sicherheitsklasse" (\[HBCI 2.2\]
//! IV.6).
//!
//! The holdings travel as MT 535 ("SRG 1998" \[Datenformate\]) in `bin`; a
//! long statement is cut by the bank and continued from a touchdown point
//! [Formals B.6.3] ("Aufsetzpunkt", "M: vom Institut wurde ein Aufsetzpunkt
//! rückgemeldet").
//!
//! Return codes [Messages C.4.3.1]: 0020 executed, 3010 "Es liegen keine
//! Einträge vor", 9210 "Konto ist kein Depotkonto".

use super::{PriceQuality, family};
use crate::types::{Currency, Touchdown};
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Ktv;

crate::group! {
    /// Parameter Depotaufstellung, group version 2 [Messages D].
    ///
    /// Wire form: `J:N:J`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct DepotStatementParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Währung der Depotaufstellung wählbar (`jn`, M).
        currency_selectable: bool [M],
        /// Kursqualität wählbar (`jn`, M).
        price_quality_selectable: bool [M],
    }
}

crate::segment! {
    /// Depotaufstellung anfordern, version 5: \[HBCI 2.2\] VII.4.3.1 a. The
    /// elements of version 6.
    pub struct HkwpdV5: "HKWPD" version 5, Request {
        /// Depot (`ktv`, M).
        depot: Ktv [M personal],
        /// Währung der Depotaufstellung (`cur`, K): only if the BPD allow it.
        currency: Option<Currency> [C],
        /// Kursqualität (`num 1`, K: 1, 2): only if the BPD allow it.
        price_quality: Option<PriceQuality> [C],
        /// Maximale Anzahl Einträge (`num ..4`, K, > 0): only if the BPD
        /// allow it.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, K): only after the bank returned one.
        touchdown: Option<Touchdown> [C],
    }
}

impl From<HkwpdV6> for HkwpdV5 {
    /// The same elements in the older version.
    fn from(hkwpd: HkwpdV6) -> Self {
        Self {
            depot: hkwpd.depot,
            currency: hkwpd.currency,
            price_quality: hkwpd.price_quality,
            max_entries: hkwpd.max_entries,
            touchdown: hkwpd.touchdown,
        }
    }
}

crate::segment! {
    /// Depotaufstellung anfordern, version 6: Messages C.4.3.1
    /// "Kundenauftrag".
    pub struct HkwpdV6: "HKWPD" version 6, Request {
        /// Depot (`ktv`, M).
        depot: Ktv [M personal],
        /// Währung der Depotaufstellung (`cur`, C): O if "Währung der
        /// Depotaufstellung wählbar" (BPD) = `J`, N otherwise.
        currency: Option<Currency> [C],
        /// Kursqualität (`code 1`, C: 1, 2): O if "Kursqualität wählbar"
        /// (BPD) = `J`, N otherwise.
        price_quality: Option<PriceQuality> [C],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe
        /// Anzahl Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Depotaufstellung rückmelden, version 5: \[HBCI 2.2\] VII.4.3.1 b.
    pub struct HiwpdV5: "HIWPD" version 5, Response {
        /// Depotaufstellung (`bin ..`, M): MT 535.
        holdings: Bytes [M personal],
    }
}

crate::segment! {
    /// Depotaufstellung rückmelden, version 6: Messages C.4.3.1
    /// "Kreditinstitutsrückmeldung".
    pub struct HiwpdV6: "HIWPD" version 6, Response {
        /// Depotaufstellung (`bin ..`, M): MT 535.
        holdings: Bytes [M personal],
    }
}

crate::segment! {
    /// Depotaufstellung Parameter, version 5: \[HBCI 2.2\] VII.4.3.1 c,
    /// without "Sicherheitsklasse".
    pub struct HiwpdsV5: "HIWPDS" version 5, Parameter {
        /// Maximale Anzahl Aufträge (`num ..3`, M).
        max_orders: Num<3> [M],
        /// Anzahl Signaturen mindestens (`num 1`, M: 0 to 3).
        min_signatures: Num<1> [M range(0..=3)],
        /// Parameter Depotaufstellung (M): the elements of DEG version 2.
        parameters: DepotStatementParameters [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Depotaufstellung Parameter, version 6: Messages C.4.3.1
    /// "Bankparameterdaten".
    HiwpdsV6: "HIWPDS" version 6, DepotStatementParameters
}

family!(
    /// HKWPD, all implemented versions.
    Hkwpd: "HKWPD", V5(HkwpdV5) = 5, V6(HkwpdV6) = 6
);
family!(
    /// HIWPD, all implemented versions: the answer has the version of the
    /// request.
    Hiwpd: "HIWPD", V5(HiwpdV5) = 5, V6(HiwpdV6) = 6
);
family!(
    /// HIWPDS, all implemented versions.
    Hiwpds: "HIWPDS", V5(HiwpdsV5) = 5, V6(HiwpdsV6) = 6
);
