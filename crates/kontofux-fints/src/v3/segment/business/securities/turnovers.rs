//! Depotumsätze: HKWDU, HIWDU and HIWDUS in versions 4 and 5 (\[HBCI 2.2\]
//! VII.4.3.2, [Messages C.4.3.2]).
//!
//! Version 4 is older than FinTS 3.0; Sparkassen offer it instead of
//! version 5. Its request has the elements of version 5
//! (Wertpapierreferenz: Referenzart and Wertpapiercode); HIWDUS 4 has no
//! "Sicherheitsklasse" (\[HBCI 2.2\] IV.6).
//!
//! The turnovers travel as MT 536 ("SRG 1998" \[Datenformate\]) in `bin`,
//! paged by touchdown points [Formals B.6.3]. "Wertpapierorder stellen nur
//! eine Teilmenge der Depotumsätze dar": transfers, free shares and capital
//! measures move a depot too.
//!
//! Return codes [Messages C.4.3.2]: 3010 "Es liegen keine Umsätze vor",
//! 9210 "keine gültige Depotnummer des Kunden".

use super::{SecurityReference, family};
use crate::types::{Date, Touchdown};
use crate::v3::segment::element::{Bytes, Num};
use crate::v3::segment::group::Ktv;

crate::group! {
    /// Parameter Depotumsätze, group version 1 [Messages D].
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct DepotTurnoverParameters {
        /// Speicherzeitraum (`num ..4`, M, > 0): for how many days back the
        /// bank keeps turnovers.
        retention_days: Num<4> [M nonzero],
    }
}

crate::segment! {
    /// Depotumsätze anfordern, version 4: \[HBCI 2.2\] VII.4.3.2 a. The
    /// elements of version 5.
    pub struct HkwduV4: "HKWDU" version 4, Request {
        /// Depot (`ktv`, M).
        depot: Ktv [M personal],
        /// Alle Depots (`jn`, M).
        all_depots: bool [M],
        /// Wertpapierreferenz (K): only this security.
        security: Option<SecurityReference> [O],
        /// Zeitraum von (`dat`, K).
        from: Option<Date> [O],
        /// Zeitraum bis (`dat`, K).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, K, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, K): only after the bank returned one.
        touchdown: Option<Touchdown> [C],
    }
}

impl From<HkwduV5> for HkwduV4 {
    /// The same elements in the older version.
    fn from(hkwdu: HkwduV5) -> Self {
        Self {
            depot: hkwdu.depot,
            all_depots: hkwdu.all_depots,
            security: hkwdu.security,
            from: hkwdu.from,
            to: hkwdu.to,
            max_entries: hkwdu.max_entries,
            touchdown: hkwdu.touchdown,
        }
    }
}

crate::segment! {
    /// Depotumsätze anfordern, version 5: Messages C.4.3.2 "Kundenauftrag".
    pub struct HkwduV5: "HKWDU" version 5, Request {
        /// Depot (`ktv`, M): "Wird die Abfrage über alle Depots gestellt, so
        /// ist ein beliebiges gültiges Depot des Kunden anzugeben."
        depot: Ktv [M personal],
        /// Alle Depots (`jn`, M).
        all_depots: bool [M],
        /// Wertpapierreferenz (DEG version 2, O): only this security.
        security: Option<SecurityReference> [O],
        /// Zeitraum von (`dat`, O).
        from: Option<Date> [O],
        /// Zeitraum bis (`dat`, O).
        to: Option<Date> [O],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Depotumsätze rückmelden, version 4: \[HBCI 2.2\] VII.4.3.2 b.
    pub struct HiwduV4: "HIWDU" version 4, Response {
        /// Umsatzauskunft (`bin ..`, M): MT 536.
        turnovers: Bytes [M personal],
    }
}

crate::segment! {
    /// Depotumsätze rückmelden, version 5: Messages C.4.3.2
    /// "Kreditinstitutsrückmeldung".
    pub struct HiwduV5: "HIWDU" version 5, Response {
        /// Umsatzauskunft (`bin ..`, M): MT 536.
        turnovers: Bytes [M personal],
    }
}

crate::segment! {
    /// Depotumsätze Parameter, version 4: \[HBCI 2.2\] VII.4.3.2 c, without
    /// "Sicherheitsklasse".
    pub struct HiwdusV4: "HIWDUS" version 4, Parameter {
        /// Maximale Anzahl Aufträge (`num ..3`, M).
        max_orders: Num<3> [M],
        /// Anzahl Signaturen mindestens (`num 1`, M: 0 to 3).
        min_signatures: Num<1> [M range(0..=3)],
        /// Parameter Depotumsätze (M).
        parameters: DepotTurnoverParameters [M],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Depotumsätze Parameter, version 5: Messages C.4.3.2
    /// "Bankparameterdaten".
    HiwdusV5: "HIWDUS" version 5, DepotTurnoverParameters
}

family!(
    /// HKWDU, all implemented versions.
    Hkwdu: "HKWDU", V4(HkwduV4) = 4, V5(HkwduV5) = 5
);
family!(
    /// HIWDU, all implemented versions.
    Hiwdu: "HIWDU", V4(HiwduV4) = 4, V5(HiwduV5) = 5
);
family!(
    /// HIWDUS, all implemented versions.
    Hiwdus: "HIWDUS", V4(HiwdusV4) = 4, V5(HiwdusV5) = 5
);
