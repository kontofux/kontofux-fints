//! Saldenabfrage: HKSAL, HISAL and HISALS in versions 5 to 8 (HBCI 2.2
//! VII.2.2; Messages C.2.1.2.1 to C.2.1.2.3).
//!
//! # Versions
//!
//! All three versions of the 2022 document are implemented (RESEARCH R 25):
//! version 6 names the account with `ktv`, versions 7 and 8 with `kti`;
//! version 8 adds "Ab Monatswechsel pfändbar" to HISAL and the parameter
//! "Eingabe Anzahl Einträge erlaubt" to HISALS.
//!
//! Version 5 is older than FinTS 3.0 (\[HBCI 2.2\] VII.2.2, 10.05.2000),
//! but comdirect and ING offer nothing newer and Sparkassen offer it with
//! version 8. HKSAL 5 has the elements of HKSAL 6;
//! HISAL 5 has "Buchungsdatum" and "Buchungsuhrzeit des Saldos" where
//! version 6 has "Überziehung" and the `tsp` "Buchungszeitpunkt"; HISALS 5
//! has no "Sicherheitsklasse" (\[HBCI 2.2\] IV.6, example
//! `HISALS:13:5:5+1+2'`).
//!
//! # Rules the codec enforces
//!
//! - Maximale Anzahl Einträge is greater than 0 (Formals B.6.3: "Der Wert 0
//!   ist nicht zulässig").
//! - Überziehung is set only when the available amount (Verfügbarer Betrag)
//!   is zero (Messages C.2.1.2, Belegungsrichtlinien "Überziehung"):
//!   [`EncodeError::NotAllowed`](crate::v3::segment::EncodeError::NotAllowed)
//!   otherwise.
//!
//! The conditions that depend on the BPD or on the dialog (Maximale Anzahl
//! Einträge only with "Eingabe Anzahl Einträge erlaubt", Aufsetzpunkt only
//! after a 3040 of the same dialog, Fälligkeit only for credit card
//! accounts) are the engine's, not the codec's. HKSAL 7 makes "Maximale
//! Anzahl Einträge" depend on a BPD flag that HISALS 7 does not carry; the
//! engine treats it as not allowed there.

use crate::types::{Currency, Date, SegmentId, Time, Touchdown};
use crate::v3::segment::Family;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti, Ktv, Sdo, Tsp};

crate::group! {
    /// Parameter Saldenabfrage, DEG version 1 (Messages D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct BalanceParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M): whether HKSAL may set
        /// "Maximale Anzahl Einträge".
        max_entries_allowed: bool [M],
    }
}

crate::segment! {
    /// Saldenabfrage, version 5: \[HBCI 2.2\] VII.2.2 a. The elements of
    /// version 6.
    pub struct HksalV5: "HKSAL" version 5, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Maximale Anzahl Einträge (`num ..4`, K, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, K): only after the bank returned one.
        touchdown: Option<Touchdown> [C],
    }
}

impl From<HksalV6> for HksalV5 {
    /// The same elements in the older version.
    fn from(hksal: HksalV6) -> Self {
        Self {
            account: hksal.account,
            all_accounts: hksal.all_accounts,
            max_entries: hksal.max_entries,
            touchdown: hksal.touchdown,
        }
    }
}

crate::segment! {
    /// Saldenabfrage, version 6: Messages C.2.1.2.1.
    pub struct HksalV6: "HKSAL" version 6, Request {
        /// Kontoverbindung Auftraggeber (`ktv`, M); with "Alle Konten" any
        /// valid account of the customer.
        account: Ktv [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0).
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Saldenabfrage, version 7: Messages C.2.1.2.2.
    pub struct HksalV7: "HKSAL" version 7, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Saldenabfrage, version 8: Messages C.2.1.2.3.
    pub struct HksalV8: "HKSAL" version 8, Request {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Alle Konten (`jn`, M).
        all_accounts: bool [M],
        /// Maximale Anzahl Einträge (`num ..4`, C, > 0): O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = `J`, N otherwise.
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Saldenrückmeldung, version 5: \[HBCI 2.2\] VII.2.2 b. One per account.
    pub struct HisalV5: "HISAL" version 5, Response {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Kontoproduktbezeichnung (`an ..30`, M).
        product_name: An<30> [M personal],
        /// Kontowährung (`cur`, M).
        currency: Currency [M],
        /// Gebuchter Saldo (`sdo`, M).
        booked: Sdo [M personal],
        /// Saldo der vorgemerkten Umsätze (`sdo`, K).
        pending: Option<Sdo> [O personal],
        /// Kreditlinie (`btg`, K).
        credit_line: Option<Btg> [O personal],
        /// Verfügbarer Betrag (`btg`, K).
        available: Option<Btg> [O personal],
        /// Bereits verfügter Betrag (`btg`, K).
        used: Option<Btg> [O personal],
        /// Buchungsdatum des Saldos (`dat`, K).
        booking_date: Option<Date> [O],
        /// Buchungsuhrzeit des Saldos (`tim`, K).
        booking_time: Option<Time> [O],
        /// Fälligkeit (`dat`, K).
        due_date: Option<Date> [O],
    }
}

crate::segment! {
    /// Saldenrückmeldung, version 6: Messages C.2.1.2.1. One per account;
    /// amounts are in the account currency.
    pub struct HisalV6: "HISAL" version 6, Response {
        /// Kontoverbindung Auftraggeber (`ktv`, M).
        account: Ktv [M personal],
        /// Kontoproduktbezeichnung (`an ..30`, M).
        product_name: An<30> [M personal],
        /// Kontowährung (`cur`, M).
        currency: Currency [M],
        /// Gebuchter Saldo (`sdo`, M).
        booked: Sdo [M personal],
        /// Saldo der vorgemerkten Umsätze (`sdo`, O).
        pending: Option<Sdo> [O personal],
        /// Kreditlinie (`btg`, O).
        credit_line: Option<Btg> [O personal],
        /// Verfügbarer Betrag (`btg`, O).
        available: Option<Btg> [O personal],
        /// Bereits verfügter Betrag (`btg`, O).
        used: Option<Btg> [O personal],
        /// Überziehung (`btg`, O): only when the available amount is zero.
        overdraft: Option<Btg> [O personal],
        /// Buchungszeitpunkt (`tsp`, O): when the booked balance was booked.
        booking_time: Option<Tsp> [O],
        /// Fälligkeit (`dat`, C): O for credit card accounts, N otherwise.
        due_date: Option<Date> [C],
    }
}

crate::segment! {
    /// Saldenrückmeldung, version 7: Messages C.2.1.2.2.
    pub struct HisalV7: "HISAL" version 7, Response {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Kontoproduktbezeichnung (`an ..30`, M).
        product_name: An<30> [M personal],
        /// Kontowährung (`cur`, M).
        currency: Currency [M],
        /// Gebuchter Saldo (`sdo`, M).
        booked: Sdo [M personal],
        /// Saldo der vorgemerkten Umsätze (`sdo`, O).
        pending: Option<Sdo> [O personal],
        /// Kreditlinie (`btg`, O).
        credit_line: Option<Btg> [O personal],
        /// Verfügbarer Betrag (`btg`, O).
        available: Option<Btg> [O personal],
        /// Bereits verfügter Betrag (`btg`, O).
        used: Option<Btg> [O personal],
        /// Überziehung (`btg`, O): only when the available amount is zero.
        overdraft: Option<Btg> [O personal],
        /// Buchungszeitpunkt (`tsp`, O).
        booking_time: Option<Tsp> [O],
        /// Fälligkeit (`dat`, C): O for credit card accounts, N otherwise.
        due_date: Option<Date> [C],
    }
}

crate::segment! {
    /// Saldenrückmeldung, version 8: Messages C.2.1.2.3.
    pub struct HisalV8: "HISAL" version 8, Response, check = hisal8_rules {
        /// Kontoverbindung international (`kti`, M).
        account: Kti [M personal],
        /// Kontoproduktbezeichnung (`an ..30`, M).
        product_name: An<30> [M personal],
        /// Kontowährung (`cur`, M).
        currency: Currency [M],
        /// Gebuchter Saldo (`sdo`, M).
        booked: Sdo [M personal],
        /// Saldo der vorgemerkten Umsätze (`sdo`, O).
        pending: Option<Sdo> [O personal],
        /// Kreditlinie (`btg`, O).
        credit_line: Option<Btg> [O personal],
        /// Verfügbarer Betrag (`btg`, O).
        available: Option<Btg> [O personal],
        /// Bereits verfügter Betrag (`btg`, O).
        used: Option<Btg> [O personal],
        /// Überziehung (`btg`, O): only when the available amount is zero.
        overdraft: Option<Btg> [O personal],
        /// Buchungszeitpunkt (`tsp`, O).
        booking_time: Option<Tsp> [O],
        /// Fälligkeit (`dat`, C): O for credit card accounts, N otherwise.
        due_date: Option<Date> [C],
        /// Ab Monatswechsel pfändbar (`btg`, O): the amount that can be
        /// seized from the turn of the month.
        seizable: Option<Btg> [O personal],
    }
}

crate::segment! {
    /// Saldenabfrage Parameter, version 5: \[HBCI 2.2\] VII.2.2 c. No
    /// transaction-specific parameters and, in the frame of HBCI 2.2 (IV.6),
    /// no "Sicherheitsklasse".
    pub struct HisalsV5: "HISALS" version 5, Parameter {
        /// Maximale Anzahl Aufträge (`num ..3`, M).
        max_orders: Num<3> [M],
        /// Anzahl Signaturen mindestens (`num 1`, M: 0 to 3).
        min_signatures: Num<1> [M range(0..=3)],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Saldenabfrage Parameter, version 6: Messages C.2.1.2.1. No
    /// transaction-specific parameters.
    HisalsV6: "HISALS" version 6
}

crate::v3::segment::parameters::parameter_segment! {
    /// Saldenabfrage Parameter, version 7: Messages C.2.1.2.2. No
    /// transaction-specific parameters.
    HisalsV7: "HISALS" version 7
}

crate::v3::segment::parameters::parameter_segment! {
    /// Saldenabfrage Parameter, version 8: Messages C.2.1.2.3.
    HisalsV8: "HISALS" version 8, BalanceParameters
}

/// HKSAL, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hksal {
    /// Version 5 (\[HBCI 2.2\] VII.2.2).
    V5(HksalV5),
    /// Version 6 (Messages C.2.1.2.1).
    V6(HksalV6),
    /// Version 7 (Messages C.2.1.2.2).
    V7(HksalV7),
    /// Version 8 (Messages C.2.1.2.3).
    V8(HksalV8),
}

impl Family for Hksal {
    const ID: SegmentId = SegmentId::from_static("HKSAL");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7, 8];
}

/// HISAL, all implemented versions: the answer has the version of the
/// request.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hisal {
    /// Version 5.
    V5(HisalV5),
    /// Version 6.
    V6(HisalV6),
    /// Version 7.
    V7(HisalV7),
    /// Version 8.
    V8(HisalV8),
}

impl Family for Hisal {
    const ID: SegmentId = SegmentId::from_static("HISAL");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7, 8];
}

/// HISALS, all implemented versions.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Hisals {
    /// Version 5.
    V5(HisalsV5),
    /// Version 6.
    V6(HisalsV6),
    /// Version 7.
    V7(HisalsV7),
    /// Version 8.
    V8(HisalsV8),
}

impl Family for Hisals {
    const ID: SegmentId = SegmentId::from_static("HISALS");
    const IMPLEMENTED: &'static [u16] = &[5, 6, 7, 8];
}

/// [Messages C.2.1.2.3] "Überziehung": "Dieses Feld darf nur belegt werden,
/// wenn der verfügbare Betrag Null ist." Enforced when writing; a bank's
/// answer is read as it comes.
fn hisal8_rules(hisal: &HisalV8, direction: Direction) -> Result<(), Violation> {
    let available = hisal.available.is_some_and(|available| available.value.mantissa() != 0);
    if direction == Direction::Encode && available && hisal.overdraft.is_some() {
        return Err(Violation::not_allowed("overdraft"));
    }
    Ok(())
}
