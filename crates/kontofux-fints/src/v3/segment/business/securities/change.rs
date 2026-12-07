//! Orderänderung: HKWOA, HIWOA and HIWOAS in version 4
//! [Messages C.4.1.3.2].
//!
//! "Es sind nur diejenigen Felder zu belegen, die tatsächlich geändert
//! werden sollen", and only those the bank lists as changeable in HIWOAS;
//! everything else needs a cancellation and a new order. "Ein Preislimit
//! kann nicht in ein Stop-Limit geändert werden." Each limit is given as a
//! value (with "Limitwährung") or as a percentage, never both. Like the
//! cancellation, the change holds only as far as the order was not executed
//! in the meantime. A bank that implements the change as a cancellation
//! and a new order reports the new identifiers with the old ones.
//!
//! Return codes [Messages C.4.1.3.2]: 3060, 3070 "Auftrag zur Ausführung
//! vorgemerkt – Prüfen Sie zu gegebener Zeit den Orderstatus", 9010 "Änderung
//! ist nicht möglich, da Ausführung bereits eingeleitet wurde", 9210
//! "inhaltlich ungültig: Wert nicht änderbar".

use super::{ImportantInformation, InformationReference, OrderStatus, family, one_identifier};
use crate::types::{Currency, Date, Decimal};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{An, Txt};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti, Ktv};

code_enum! {
    /// Verrechnungskonto änderbar (`code 1`, element version 2: 0, 1, 2)
    /// [Messages D].
    pub enum ClearingAccountChange {
        /// 0: not changeable.
        No = "0",
        /// 1: to an account at the depot bank.
        Internal = "1",
        /// 2: to an account at the depot bank or another bank.
        Any = "2",
    }
}

crate::group! {
    /// Parameter Wertpapierorderänderung, group version 4 [Messages D]:
    /// what a change may touch.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ChangeParameters {
        /// Art des Limits änderbar (`jn`, M).
        limit_kind_changeable: bool [M],
        /// Zulässige Limitarten (`an ..99`, C): M if the kind of limit is
        /// changeable, N otherwise.
        limit_kinds: Option<An<99>> [C],
        /// Preislimit änderbar (`jn`, M).
        price_limit_changeable: bool [M],
        /// Stopplimit änderbar (`jn`, M).
        stop_limit_changeable: bool [M],
        /// Zweites Preislimit änderbar (`jn`, M).
        second_price_limit_changeable: bool [M],
        /// Trailingabstand änderbar (`jn`, M).
        trailing_distance_changeable: bool [M],
        /// Art des Zeitlimits änderbar (`jn`, M).
        time_limit_kind_changeable: bool [M],
        /// Zulässige Zeitlimits (`an ..99`, C): M if the kind of time limit
        /// is changeable, N otherwise.
        time_limits: Option<An<99>> [C],
        /// Zeitlimit änderbar (`jn`, M).
        time_limit_changeable: bool [M],
        /// Verrechnungskonto änderbar (`code 1`, M: 0, 1, 2).
        clearing_account: ClearingAccountChange [M],
        /// Telefonnummer verpflichtend (`jn`, M).
        phone_mandatory: bool [M],
        /// Nominale änderbar (`jn`, M).
        nominal_changeable: bool [M],
        /// Wichtige Informationen verpflichtend (`jn`, M).
        information_mandatory: bool [M],
        /// Maximal zulässiger Auftragswert (`btg`, O).
        max_order_value: Option<Btg> [O],
    }
}

crate::segment! {
    /// Wertpapierorderänderung, version 4: Messages C.4.1.3.2
    /// "Kundenauftrag".
    pub struct HkwoaV4: "HKWOA" version 4, Request, check = hkwoa_rules {
        /// Depot (`ktv`, M).
        depot: Ktv [M personal],
        /// Auftragsidentifikation (`an ..99`, C): M if "Ordernummer" is
        /// empty, O otherwise.
        order_id: Option<OrderId> [C],
        /// Ordernummer (`an ..99`, C): M if "Auftragsidentifikation" is
        /// empty, O otherwise.
        order_number: Option<OrderId> [C],
        /// Art des Limits (`an 4`, O): a `B:22F:` TOOR code (`MAKT`, `LMTO`,
        /// `STOP`, `STLI`, `MTLO`) or the bank's own.
        limit_kind: Option<An<4>> [O],
        /// Limitwährung (`cur`, C): M if "Prozentlimit" is empty and a limit
        /// value is given, N otherwise.
        limit_currency: Option<Currency> [C],
        /// Preislimit, Wert (`wrt`, C): O if "Prozentlimit" is empty, N
        /// otherwise.
        price_limit: Option<Decimal> [C],
        /// Stopplimit, Wert (`wrt`, C): O if "Stopplimit, Prozent" is empty.
        stop_limit: Option<Decimal> [C],
        /// Zweites Preislimit, Wert (`wrt`, C): O if its percentage is empty.
        second_price_limit: Option<Decimal> [C],
        /// Trailingabstand, Wert (`wrt`, C): O if its percentage is empty.
        trailing_distance: Option<Decimal> [C],
        /// Prozentlimit (`wrt`, C): O if "Preislimit, Wert" is empty.
        percent_limit: Option<Decimal> [C],
        /// Stopplimit, Prozent (`wrt`, C): O if "Stopplimit, Wert" is empty.
        stop_limit_percent: Option<Decimal> [C],
        /// Zweites Preislimit, Prozent (`wrt`, C): O if its value is empty.
        second_price_limit_percent: Option<Decimal> [C],
        /// Trailingabstand, Prozent (`wrt`, C): O if its value is empty.
        trailing_distance_percent: Option<Decimal> [C],
        /// Art des Zeitlimits (`an 4`, O): a `B:22F:` TILI code.
        time_limit_kind: Option<An<4>> [O],
        /// Zeitlimit (`dat`, O).
        time_limit: Option<Date> [O],
        /// Verrechnungskonto (`kti`, O).
        clearing_account: Option<Kti> [O personal],
        /// Nominale (`wrt`, O).
        nominal: Option<Decimal> [O],
        /// Telefon (`an ..35`, C): M if "Telefonnummer verpflichtend" (BPD)
        /// = `J`, O otherwise; for questions.
        phone: Option<An<35>> [C personal],
        /// Referenz auf wichtige Informationen (DEG version 2, O, up to 99).
        information: Vec<InformationReference> [O *99],
    }
}

crate::segment! {
    /// Wertpapierorderänderung bestätigen, version 4: Messages C.4.1.3.2
    /// "Kreditinstitutsrückmeldung".
    pub struct HiwoaV4: "HIWOA" version 4, Response {
        /// Erneutes Senden erforderlich (`jn`, M).
        resend_required: bool [M],
        /// Auftragsidentifikation (`an ..99`, C): M if it changed.
        order_id: Option<OrderId> [C],
        /// Auftragsidentifikation alt (`an ..99`, C): M if one was given and
        /// it changed, N otherwise.
        previous_order_id: Option<OrderId> [C],
        /// Ordernummer (`an ..99`, C): M if it changed.
        order_number: Option<OrderId> [C],
        /// Ordernummer alt (`an ..99`, C): M if one was given and it changed,
        /// N otherwise.
        previous_order_number: Option<OrderId> [C],
        /// Wertpapierorderstatus (`code ..2`, element version 2, O: 0 to 11).
        status: Option<OrderStatus> [O],
        /// Auftragsbezogene Informationen (`txt ..2048`, O).
        information: Option<Txt<2048>> [O personal],
        /// Wichtige Informationen (DEG version 2, O, up to 99).
        important_information: Vec<ImportantInformation> [O *99],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Wertpapierorderänderung Parameter, version 4: Messages C.4.1.3.2
    /// "Bankparameterdaten".
    HiwoasV4: "HIWOAS" version 4, ChangeParameters
}

family!(
    /// HKWOA, all implemented versions.
    Hkwoa: "HKWOA", V4(HkwoaV4) = 4
);
family!(
    /// HIWOA, all implemented versions.
    Hiwoa: "HIWOA", V4(HiwoaV4) = 4
);
family!(
    /// HIWOAS, all implemented versions.
    Hiwoas: "HIWOAS", V4(HiwoasV4) = 4
);

/// [Messages C.4.1.3.2] the rules between the elements of HKWOA, in table
/// order: the order named by at least one identifier; "Limitwährung" M if
/// a limit is given as a value, N otherwise ("M: „Prozentlimit“ leer und
/// … Wert belegt; N: sonst"); each limit a value or a percentage, never
/// both (the percentage is reported).
fn hkwoa_rules(hkwoa: &HkwoaV4, _: Direction) -> Result<(), Violation> {
    one_identifier(hkwoa.order_id.as_ref(), hkwoa.order_number.as_ref())?;
    let limits = [
        (&hkwoa.price_limit, &hkwoa.percent_limit, "percent_limit"),
        (&hkwoa.stop_limit, &hkwoa.stop_limit_percent, "stop_limit_percent"),
        (&hkwoa.second_price_limit, &hkwoa.second_price_limit_percent, "second_price_limit_percent"),
        (&hkwoa.trailing_distance, &hkwoa.trailing_distance_percent, "trailing_distance_percent"),
    ];
    let any_value = limits.iter().any(|(value, _, _)| value.is_some());
    match (hkwoa.limit_currency.is_some(), any_value) {
        (false, true) => return Err(Violation::missing("limit_currency")),
        (true, false) => return Err(Violation::not_allowed("limit_currency")),
        _ => {}
    }
    match limits.iter().find(|(value, percent, _)| value.is_some() && percent.is_some()) {
        Some((_, _, field)) => Err(Violation::not_allowed(field)),
        None => Ok(()),
    }
}
