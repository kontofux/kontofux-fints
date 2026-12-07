//! Wertpapiere: the securities business of [Messages C.4], as far as this
//! crate implements it: the depot statement and its turnovers, the
//! securities order and what follows it (status, change, cancellation).
//!
//! | Module | Transaction | Segments | Source |
//! |---|---|---|---|
//! | [`depot`] | Depotaufstellung (MT 535) | HKWPD, HIWPD, HIWPDS 5, 6 | HBCI 2.2 VII.4.3.1, Messages C.4.3.1 |
//! | [`turnovers`] | Depotumsätze (MT 536) | HKWDU, HIWDU, HIWDUS 4, 5 | HBCI 2.2 VII.4.3.2, Messages C.4.3.2 |
//! | [`order`] | Wertpapierorder (MT 502 erweitert) | HKWPO, HIWPO, HIWPOS 5 | Messages C.4.1.2.3 |
//! | [`status`] | Orderstatus | HKWSO, HIWSO, HIWSOS 5 | Messages C.4.2.2.3 |
//! | [`change`] | Orderänderung | HKWOA, HIWOA, HIWOAS 4 | Messages C.4.1.3.2 |
//! | [`cancel`] | Orderstreichung | HKWPS, HIWPS, HIWPSS 3 | Messages C.4.1.4 |
//!
//! # Versions
//!
//! The highest version the 2022 document defines for each transaction
//! [Messages E "Segmentkennungen und Segmentversionen": WPD 6, WDU 5,
//! WPO 3, 4, 5, WSO 3, 4, 5, WOA 3, 4, WPS 3], and the HBCI 2.2 versions
//! HKWPD 5 and HKWDU 4 that comdirect, ING and Sparkassen still offer
//! instead. The older versions of the
//! order transactions differ in elements the regulation of 2018 (MiFID II,
//! PRIIPs) added and are not implemented; each is a new struct and family
//! variant when a bank needs it.
//!
//! The other transactions of the chapter are documented extension points,
//! each a module of its own when it is implemented: Wichtige Informationen
//! anfordern (HKWPH), Fondsorder (HKWFO), Orderanzeige, Orderhistorie
//! (HKWOH), Abfrage von Wertpapierreferenznummern (HKWPR),
//! Wertpapierstammdaten (HKWSD), Wertpapierkurse (HKWPK),
//! Wertpapierinformationen (HKWPI), Festpreisgeschäft (HKWFP, HKFPO) and
//! Neuemissionen (HKNEZ).
//!
//! # Payloads
//!
//! The SWIFT messages travel as `bin` and are never interpreted here
//! [Messages C.4 "Generell werden für das Wertpapiergeschäft
//! S.W.I.F.T.-Formate zugrunde gelegt"]: MT 535 (holdings), MT 536
//! (transactions), MT 502 (orders and their copies), MT 513 (execution
//! notice), MT 515 (settlement); the ex-ante cost disclosure is a PDF.
//! `kontofux-fints-formats` reads MT 535 and MT 536.
//!
//! # Rules the engine checks, not the codec
//!
//! The conditions of the "Restriktionen" column that depend on the bank's
//! parameters (currency, price quality and number of entries only where the
//! BPD allow them; a clearing account where the BPD make it mandatory) or on
//! the dialog (a touchdown point only after 3040) are the operations'
//! ([`crate::op`]). Those between the elements of one segment ("M:
//! Ordernummer leer") are rules of the segment, listed with its fields.

pub mod cancel;
pub mod change;
pub mod depot;
pub mod order;
pub mod status;
pub mod turnovers;

use crate::types::Date;
use crate::types::Time;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{An, Bytes, Num, Txt};
use crate::v3::segment::field::Violation;

/// Declares the family of a segment: its implemented versions, ascending.
macro_rules! family {
    ($(#[$meta:meta])* $name:ident: $id:literal, $($variant:ident($segment:ty) = $version:literal),+) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        pub enum $name {
            $(
                #[doc = concat!("Version ", stringify!($version), ".")]
                $variant($segment),
            )+
        }

        impl $crate::v3::segment::Family for $name {
            const ID: $crate::types::SegmentId = $crate::types::SegmentId::from_static($id);
            const IMPLEMENTED: &'static [u16] = &[$($version),+];
        }
    };
}
pub(crate) use family;

code_enum! {
    /// Referenzart (`code 1`, element version 2) [Messages D "Referenzart"]:
    /// how a security is named.
    pub enum ReferenceKind {
        /// ISIN.
        Isin = "1",
        /// WKN, the German securities identification number.
        Wkn = "2",
        /// A reference of the bank's own.
        BankInternal = "3",
        /// The name of an index.
        IndexName = "4",
    }
}

crate::group! {
    /// Wertpapierreferenz, group version 2 [Messages D]: one security, for
    /// example to restrict the turnovers to it.
    ///
    /// Wire form: `1:DE0005140008`.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct SecurityReference {
        /// Referenzart (`code 1`, M: 1 to 4).
        kind: ReferenceKind [M],
        /// Wertpapiercode (`an ..30`, M).
        code: An<30> [M],
    }
}

code_enum! {
    /// Kursqualität (`code 1`, element version 2) [Messages D
    /// "Kursqualität"]: how current the prices of a depot valuation are.
    /// "Dies stellt lediglich einen Wunsch des Kunden dar."
    pub enum PriceQuality {
        /// Delayed.
        Delayed = "1",
        /// Realtime.
        Realtime = "2",
    }
}

code_enum! {
    /// Art der wichtigen Informationen (`code 1`, element version 2)
    /// [Messages D].
    pub enum InformationKind {
        /// Allgemeine wichtige Informationen: general notices on the
        /// securities business.
        General = "1",
        /// Spezielle wichtige Informationen: notices on one category of
        /// securities.
        Special = "2",
    }
}

crate::group! {
    /// Referenz auf wichtige Informationen, group version 2 [Messages D]:
    /// the version of the important information the customer has seen,
    /// which an order names where the BPD make it mandatory.
    ///
    /// Wire form: `1::20261201:3` or `2:Optionsscheine:20261201:1`.
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct InformationReference {
        /// Art der wichtigen Informationen (`code 1`, M: 1, 2).
        kind: InformationKind [M],
        /// Kategorie der wichtigen Informationen (`an ..30`, O).
        category: Option<An<30>> [O],
        /// Datum (`dat`, M).
        date: Date [M],
        /// Versionsnummer (`num ..3`, M).
        version: Num<3> [M],
    }
}

crate::group! {
    /// Wichtige Informationen, group version 2 [Messages D]: a notice the
    /// customer must be shown and must confirm before an order
    /// [Messages C.4.1.2.3 "Liegen wichtige Informationen vor, so müssen sie
    /// dem Kunden angezeigt und vom Kunden explizit bestätigt werden"].
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct ImportantInformation {
        /// Art der wichtigen Informationen (`code 1`, M: 1, 2).
        kind: InformationKind [M],
        /// Kategorie der wichtigen Informationen (`an ..30`, O).
        category: Option<An<30>> [O],
        /// Datum (`dat`, M).
        date: Date [M],
        /// Versionsnummer (`num ..3`, M).
        version: Num<3> [M],
        /// Wertpapierhinweis (`txt ..2048`, M).
        notice: Txt<2048> [M],
    }
}

code_enum! {
    /// Wertpapierorderstatus (`code ..2`, element version 3, 0 to 17)
    /// [Messages D]. Element version 2 (0 to 11), used by HIWPO, HIWOA and
    /// HIWPS, is the beginning of the same list.
    ///
    /// The codes have no leading zeros; a state padded to two digits (`01`)
    /// is read tolerantly as the state it pads
    /// ([`DeviationKind::PaddedCode`](crate::compat::DeviationKind::PaddedCode)).
    pub enum OrderStatus: padded {
        /// 0: Nicht verfügbar: the reference is unknown.
        NotAvailable = "0",
        /// 1: Auftrag zur Ausführung vorgemerkt: on its way to the
        /// processing system.
        Recorded = "1",
        /// 2: Auftrag zur Ausführung angenommen: accepted by the processing
        /// system; for a change or cancellation not yet its effect.
        Accepted = "2",
        /// 3: Auftrag abgelehnt.
        Rejected = "3",
        /// 4: Orderänderung vorgemerkt.
        ChangeRecorded = "4",
        /// 5: Orderstreichung vorgemerkt.
        CancellationRecorded = "5",
        /// 6: Order ausgeführt: can no longer be changed or cancelled.
        Executed = "6",
        /// 7: Order teilausgeführt.
        PartlyExecuted = "7",
        /// 8: Order abgerechnet.
        Settled = "8",
        /// 9: Order gemäß Kundenwunsch gestrichen.
        CancelledByCustomer = "9",
        /// 10: Order gemäß Usancen gestrichen: by the bank or the exchange.
        CancelledByMarket = "10",
        /// 11: Order abgelaufen.
        Expired = "11",
        /// 12: gelöschte Direkthandelsorders.
        DirectTradeDeleted = "12",
        /// 13: Überprüfung Orderbuch Direkthandel.
        DirectTradeCheck = "13",
        /// 14: alle Direkthandelsorders.
        DirectTradeAll = "14",
        /// 15: offene Direkthandelsorder.
        DirectTradeOpen = "15",
        /// 16: ausgeführte Direkthandelsorder.
        DirectTradeExecuted = "16",
        /// 17: abgerechnete Direkthandelsorder.
        DirectTradeSettled = "17",
    }
}

crate::group! {
    /// Datensatz Zielmarkt, group version 1 [Messages D]: one criterion of
    /// the target market of a security (MiFID II).
    #[derive(Clone, PartialEq, Eq, Hash)]
    pub struct TargetMarketRecord {
        /// Bezeichnung Kriterium (`an ..50`, M).
        criterion: An<50> [M],
        /// Produktkriteriumsausprägung (`an ..200`, O).
        positive: Option<An<200>> [O],
        /// Negative Produktkriteriumsausprägung (`an ..200`, O).
        negative: Option<An<200>> [O],
    }
}

crate::group! {
    /// Zielmarktdaten, group version 1 [Messages D]: up to 30 criteria.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub struct TargetMarket(pub Vec<TargetMarketRecord>) [M *30];
}

crate::group! {
    /// Orderanzeigeinformation, group version 2 [Messages D]: a copy of the
    /// original order (MT 502 with `A:23G:` "/COPY" [Messages C.4.2.2.3])
    /// and when the bank accepted or refused it.
    #[derive(Clone, PartialEq, Eq)]
    pub struct OrderDisplay {
        /// Wertpapierorder (`bin ..`, M): MT 502.
        order: Bytes [M personal],
        /// Datum Bestätigung/Ablehnung (`dat`, status "K" in the table, read
        /// as O).
        date: Option<Date> [O],
        /// Zeit Bestätigung/Ablehnung (`tim`, status "K", read as O).
        time: Option<Time> [O],
    }
}

crate::group! {
    /// Auftragsfilter, group version 4 [Messages D]: the order states asked
    /// for, any of them ("Oder-Verknüpfung"), 1 to 9.
    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub struct OrderFilter(pub Vec<OrderStatus>) [M *9];
}

/// [Messages C.4.1.3.2, C.4.1.4, C.4.2.2.3] Auftragsidentifikation "M:
/// „Ordernummer“ leer", Ordernummer "M: „Auftragsidentifikation“ leer": an
/// order is named by at least one of them; reported as the missing
/// Auftragsidentifikation.
pub(crate) fn one_identifier(order_id: Option<&OrderId>, order_number: Option<&OrderId>) -> Result<(), Violation> {
    match (order_id, order_number) {
        (None, None) => Err(Violation::missing("order_id")),
        _ => Ok(()),
    }
}
