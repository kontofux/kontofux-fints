//! The debtor's side of SEPA direct debits: SEPA-Lastschriftwiderspruch
//! (HKDSW, HIDSWS) [Messages C.10.2.5.2] and Bestand rückgabefähiger
//! SEPA-Lastschriften (HKDSB, HIDSB, HIDSBS) [Messages C.10.2.5.3], all
//! version 1, the only one in the 2022 document [Messages E.1, no. 32 to
//! 34, 366, 367].
//!
//! The payer may object to a core debit within the scheme's periods; B2B
//! debits are excluded ("Eine Ausnahme hiervon bildet die B2B-Direct
//! Debit"). None of the segments states a period: the list holds what can
//! be returned, for as many days back as "Speicherzeitraum" says, and the
//! bank refuses a late objection with 9010 "Rückgabefrist überschritten".
//!
//! # What identifies the debit
//!
//! | HKDSW | "Senden der Auftragsdaten erforderlich" = J | = N |
//! |---|---|---|
//! | Kontoverbindung Kunde, Buchungszeitpunkt, Betrag, Kontoverbindung and Name Zahlungsempfänger | M | O |
//! | Auftragsidentifikation | O | M |
//!
//! The other elements are optional; "sollten möglichst viele Daten der
//! Buchung angegeben werden". The condition depends on the BPD, so the
//! operation checks it. No data segment answers: 0010 or 9010 with the
//! reason (unknown, not returnable, too late, ambiguous).

use super::{family, parameters};
use crate::types::{Date, Touchdown};
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kti, Tsp};

code_enum! {
    /// Rückgabegrund (Messages D): why the payer objects.
    pub enum ReturnReasonCode {
        /// Kein Mandat vorhanden.
        NoMandate = "MD01",
        /// Widerspruch gegen eine autorisierte Lastschrift.
        Disputed = "MD06",
    }
}

crate::group! {
    /// Parameter Bestand SEPA-Lastschriftwiderspruch, version 1 [Messages D].
    ///
    /// Wire form: `N:J:56`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ReturnableDebitsParameters {
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Zeitraum möglich (`jn`, M): whether HKDSB may name a period.
        period_allowed: bool [M],
        /// Speicherzeitraum (`num ..4`, M, > 0): for how many days back the
        /// bank lists debits.
        retention_days: Num<4> [M nonzero],
    }
}

crate::group! {
    /// Parameter SEPA-Lastschriftwiderspruch, version 1 [Messages D].
    ///
    /// Wire form: `J` or `N:3,5:EUR`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ReturnDebitParameters {
        /// Senden der Auftragsdaten erforderlich (`jn`, M).
        order_data_required: bool [M],
        /// Rückgabepreis (`btg`, O): the price of an objection.
        price: Option<Btg> [O],
    }
}

crate::segment! {
    /// Bestand SEPA-Lastschriftwiderspruch anfordern, version 1: Messages
    /// C.10.2.5.3 "Kundenauftrag".
    pub struct HkdsbV1: "HKDSB" version 1, Request {
        /// Kontoverbindung international Kunde (`kti`, M): the debited
        /// account.
        account: Kti [M personal],
        /// Von Datum (`dat`, C: O if "Zeitraum möglich" = J).
        from: Option<Date> [C],
        /// Bis Datum (`dat`, C: O if "Zeitraum möglich" = J).
        until: Option<Date> [C],
        /// Maximale Anzahl Einträge (`num ..4`, C: > 0, O if "Eingabe Anzahl
        /// Einträge erlaubt" = J).
        max_entries: Option<Num<4>> [C nonzero],
        /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Bestand SEPA-Lastschriftwiderspruch rückmelden, version 1: Messages
    /// C.10.2.5.3 "Kreditinstitutsrückmeldung". One per debit.
    pub struct HidsbV1: "HIDSB" version 1, Response, check = listed_amount {
        /// Kontoverbindung international Kunde (`kti`, M): the debited
        /// account.
        account: Kti [M personal],
        /// Buchungszeitpunkt (`tsp`, M): may lie in the future (a
        /// pre-notification).
        booked: Tsp [M],
        /// Betrag (`btg`, M, > 0).
        amount: Btg [M],
        /// Kontoverbindung international Zahlungsempfänger (`kti`, M): the
        /// creditor's account. A debit without it can still be returned, so
        /// an empty element costs the user neither it nor the rest of the
        /// list.
        creditor_account: Option<Kti> [M tolerated personal],
        /// Name Zahlungsempfänger (`an ..70`, M), read like the account.
        creditor_name: Option<An<70>> [M tolerated personal],
        /// Code zur Identifizierung des Geschäfts (`an ..35`, O): SWIFT
        /// transaction code, GVC, Primanota and text key extension, joined
        /// by `+`.
        transaction_code: Option<An<35>> [O],
        /// Ende-zu-Ende-Identifikation (`an ..35`, O).
        end_to_end_id: Option<An<35>> [O personal],
        /// Mandatsreferenz (`an ..35`, O).
        mandate_id: Option<An<35>> [O personal],
        /// Gläubiger-ID (`an ..35`, O).
        creditor_id: Option<An<35>> [O personal],
        /// Verwendungszweck SEPA (`an ..140`, O).
        purpose: Option<An<140>> [O personal],
        /// Auftragsidentifikation (`an ..99`, O): names the debit in HKDSW.
        order_id: Option<OrderId> [O],
        /// Valuta (`dat`, O).
        value_date: Option<Date> [O],
        /// Widerrufen (`jn`, M): whether the debit was returned already.
        revoked: bool [M],
        /// Datum Widerrufen (`dat`, O).
        revoked_on: Option<Date> [O],
    }
}

/// [Messages C.10.2.5.3] Betrag "> 0".
fn listed_amount(hidsb: &HidsbV1, _: Direction) -> Result<(), Violation> {
    positive(Some(&hidsb.amount))
}

fn positive(amount: Option<&Btg>) -> Result<(), Violation> {
    match amount {
        Some(amount) if amount.value.mantissa() <= 0 => Err(Violation::invalid("amount")),
        _ => Ok(()),
    }
}

parameters! {
    /// Bestand Lastschriftwiderspruch Parameter, version 1: Messages
    /// C.10.2.5.3 "Bankparameterdaten".
    HidsbsV1: "HIDSBS" version 1, ReturnableDebitsParameters
}

crate::segment! {
    /// SEPA-Lastschriftwiderspruch einreichen, version 1: Messages C.10.2.5.2
    /// "Kundenauftrag".
    pub struct HkdswV1: "HKDSW" version 1, Request, check = returned_amount {
        /// Kontoverbindung international Kunde (`kti`, C).
        account: Option<Kti> [C personal],
        /// Buchungszeitpunkt (`tsp`, C): in the future for a debit refused
        /// before it is booked (SDD-Refusal).
        booked: Option<Tsp> [C],
        /// Betrag (`btg`, C, > 0).
        amount: Option<Btg> [C],
        /// Kontoverbindung international Zahlungsempfänger (`kti`, C).
        creditor_account: Option<Kti> [C personal],
        /// Name Zahlungsempfänger (`an ..70`, C).
        creditor_name: Option<An<70>> [C personal],
        /// Code zur Identifizierung des Geschäfts (`an ..35`, O).
        transaction_code: Option<An<35>> [O],
        /// Ende-zu-Ende-Identifikation (`an ..35`, O).
        end_to_end_id: Option<An<35>> [O personal],
        /// Mandatsreferenz (`an ..35`, O).
        mandate_id: Option<An<35>> [O personal],
        /// Gläubiger-ID (`an ..35`, O).
        creditor_id: Option<An<35>> [O personal],
        /// Rückgabegrund (`code 4`, O).
        reason: Option<ReturnReasonCode> [O],
        /// Verwendungszweck SEPA (`an ..140`, O).
        purpose: Option<An<140>> [O personal],
        /// Auftragsidentifikation (`an ..99`, C).
        order_id: Option<OrderId> [C],
    }
}

/// [Messages C.10.2.5.2] Betrag "> 0".
fn returned_amount(hkdsw: &HkdswV1, _: Direction) -> Result<(), Violation> {
    positive(hkdsw.amount.as_ref())
}

parameters! {
    /// SEPA-Lastschriftwiderspruch Parameter, version 1: Messages
    /// C.10.2.5.2 "Bankparameterdaten".
    HidswsV1: "HIDSWS" version 1, ReturnDebitParameters
}

family! {
    /// HKDSB, all implemented versions.
    Hkdsb: "HKDSB" { V1(HkdsbV1) = 1 }
}

family! {
    /// HIDSB, all implemented versions.
    Hidsb: "HIDSB" { V1(HidsbV1) = 1 }
}

family! {
    /// HIDSBS, all implemented versions.
    Hidsbs: "HIDSBS" { V1(HidsbsV1) = 1 }
}

family! {
    /// HKDSW, all implemented versions.
    Hkdsw: "HKDSW" { V1(HkdswV1) = 1 }
}

family! {
    /// HIDSWS, all implemented versions.
    Hidsws: "HIDSWS" { V1(HidswsV1) = 1 }
}
