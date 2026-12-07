//! Data element groups shared by many segments: the "mehrfach verwendete
//! Elemente" of Messages B.
//!
//! A group nested in another group is written without shortening, so that
//! the positions after it stay unambiguous (Formals H.1.2): its empty
//! optional elements keep their separators. At the end of the enclosing
//! group or segment, trailing empty elements are truncated as everywhere
//! (Formals H.1.5).

use super::element::{An, Country};
use super::field::{Direction, Violation};
use crate::types::{Bic, Currency, Date, Decimal, Iban, Time};

crate::group! {
    /// Kreditinstitutskennung (`kik`, Messages B.2): country and bank code.
    ///
    /// Wire form: `280:10020030`.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct Kik {
        /// Länderkennzeichen (`ctr`, M).
        country: Country [M],
        /// Kreditinstitutscode (`an ..30`, C: mandatory where the country has
        /// bank codes, as in Germany).
        code: Option<An<30>> [C],
    }
}

crate::group! {
    /// Kontoverbindung (`ktv`, Messages B.3.1, version 3): a national account.
    ///
    /// Wire form: `1234567::280:10020030` (number, no sub-account, bank).
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct Ktv {
        /// Konto-/Depotnummer (`id`, M).
        number: An<30> [M],
        /// Unterkontomerkmal (`id`, C: where the UPD name one).
        subaccount: Option<An<30>> [C],
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
    }
}

crate::group! {
    /// Kontoverbindung international (`kti`, Messages B.3.2, version 1): IBAN
    /// and BIC and/or the national elements.
    ///
    /// Wire form: `DE89370400440532013000:COBADEFFXXX` or
    /// `::1234567::280:10020030`.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct Kti, check = kti_rules {
        /// IBAN (`an ..34`, O; with it the BIC is mandatory).
        iban: Option<Iban> [O],
        /// BIC (`an ..11`, C: M with an IBAN).
        bic: Option<Bic> [C],
        /// Konto-/Depotnummer (`id`, O).
        number: Option<An<30>> [O],
        /// Unterkontomerkmal (`id`, O).
        subaccount: Option<An<30>> [O],
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
    }
}

/// [Messages B.3.2] "Falls das Datenelement IBAN belegt ist, so muss auch das
/// Datenelement BIC belegt sein."
fn kti_rules(kti: &Kti, _: Direction) -> Result<(), Violation> {
    if kti.iban.is_some() && kti.bic.is_none() {
        return Err(Violation::missing("bic"));
    }
    Ok(())
}

crate::group! {
    /// Betrag (`btg`, Messages B.1): a value and its currency.
    ///
    /// Wire form: `4567,89:EUR`. The value is never negative: the sign of an
    /// amount travels in a separate debit/credit element where it exists.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Btg {
        /// Wert (`wrt`, M).
        value: Decimal [M],
        /// Währung (`cur`, M).
        currency: Currency [M],
    }
}

crate::group! {
    /// Kontoverbindung ZV international (`ktz`, Messages B.3.3, version 1): a
    /// SEPA account with IBAN and BIC, plus the national elements.
    ///
    /// Wire form: `J:DE89370400440532013000:COBADEFFXXX:0532013000::280:37040044`.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct Ktz, check = ktz_rules {
        /// Kontoverwendung SEPA (`jn`, M): whether the account can be used for
        /// SEPA payments.
        sepa: bool [M],
        /// IBAN (`an ..34`, C: M if `sepa`, empty otherwise).
        iban: Option<Iban> [C],
        /// BIC (`an ..11`, C: M if `sepa`, empty otherwise).
        bic: Option<Bic> [C],
        /// Konto-/Depotnummer (`id`, M).
        number: An<30> [M],
        /// Unterkontomerkmal (`id`, C: M where the bank names one in the UPD).
        subaccount: Option<An<30>> [C],
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
    }
}

/// [Messages B.3.3] IBAN and BIC: "M: wenn Kontoverwendung SEPA = J; leer:
/// sonst".
fn ktz_rules(ktz: &Ktz, _: Direction) -> Result<(), Violation> {
    match (ktz.sepa, ktz.iban.is_some(), ktz.bic.is_some()) {
        (true, false, _) => Err(Violation::missing("iban")),
        (true, _, false) => Err(Violation::missing("bic")),
        (false, true, _) => Err(Violation::not_allowed("iban")),
        (false, _, true) => Err(Violation::not_allowed("bic")),
        _ => Ok(()),
    }
}

code_enum! {
    /// Soll-Haben-Kennzeichen (Messages B.4, element version 2): the sign of
    /// a balance.
    pub enum CreditDebit: closed {
        /// Haben: a credit balance, positive.
        Credit = "C",
        /// Soll: a debit balance, negative.
        Debit = "D",
    }
}

crate::group! {
    /// Saldo (`sdo`, Messages B.4, version 2): a balance at a point in time.
    ///
    /// Wire form: `C:1500,:EUR:20261204:120000`. The amount itself is never
    /// negative; [`CreditDebit`] carries the sign.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Sdo {
        /// Soll-Haben-Kennzeichen (`code 1`, M: `C`, `D`).
        sign: CreditDebit [M],
        /// Betrag (`btg`, M).
        amount: Btg [M],
        /// Datum (`dat`, M).
        date: Date [M],
        /// Uhrzeit (`tim`, O).
        time: Option<Time> [O],
    }
}

crate::group! {
    /// Zeitstempel (`tsp`, Messages B.6, version 1): a date with an optional
    /// time.
    ///
    /// Wire form: `20261204:120000` or `20261204`.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Tsp {
        /// Datum (`dat`, M).
        date: Date [M],
        /// Uhrzeit (`tim`, O).
        time: Option<Time> [O],
    }
}
