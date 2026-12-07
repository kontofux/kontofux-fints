//! Wertpapierorder: HKWPO, HIWPO and HIWPOS in version 5
//! [Messages C.4.1.2.3].
//!
//! The order itself is an MT 502 "(erweitert)" in the version "SRG 2002"
//! [Messages C.4.1.2.3 "Belegungsrichtlinien", Datenformate C.1.2], carried
//! as transparent `bin`; its depot equals field `B2:97A:` qualifier `SAFE`,
//! its clearing account field `B2:97A:` qualifier `CASH`.
//!
//! # Resubmission
//!
//! A bank may hold an order back until the customer has read the current
//! "wichtige Informationen" (return code 3060, "Erneutes Senden
//! erforderlich" = `J` with the information in HIWPO). The customer
//! confirms by sending the order again with the Auftragsidentifikation or
//! Ordernummer of the answer: with the MT 502 again where the bank asked
//! for it (`J`), without it otherwise [Messages C.4 (MiFID notes),
//! C.4.1.2.3 "Wertpapierorder"]. The first submission leaves both
//! identifiers empty.
//!
//! # The answer
//!
//! HIWPO ("Anzahl: n"): the order's identifiers, its state, information
//! related to it, an execution notice (MT 513) or settlement (MT 515) where
//! one exists already, the ex-ante cost disclosure (PDF, base64 where
//! HIWPOS says so), target market data and new important information.
//! Return codes [Messages C.4.1.2.3]: 0010, 3060, 3820 ("Prüfen Sie zu
//! gegebener Zeit den Orderstatus"), 9010, 9210, 9220, 9230.

use super::{ImportantInformation, InformationReference, OrderStatus, TargetMarket, family};
use crate::types::Touchdown;
use crate::v3::segment::business::OrderId;
use crate::v3::segment::element::{An, Bytes, Num, Txt};
use crate::v3::segment::group::{Btg, Kti, Ktv};

code_enum! {
    /// Region (`code 1`, element version 2) [Messages D]: where the bank
    /// lets the customer trade.
    pub enum Region {
        /// 0: keine Einschränkung.
        Any = "0",
        /// 1: nur Inland (all exchanges of the euro area count as domestic).
        Domestic = "1",
        /// 2: nur Ausland.
        Foreign = "2",
    }
}

code_enum! {
    /// Abweichendes Verrechnungskonto erlaubt (`code 1`, element version 2,
    /// 0 to 8) [Messages D]: whether field `B2:97A:` of the MT 502 may name
    /// a cash account other than the depot's, for a purchase and for a
    /// sale: not at all, only at the depot bank (internal), or also at
    /// another bank (any).
    pub enum ClearingAccountRule {
        /// 0: purchase not allowed, sale not allowed.
        BuyNoneSellNone = "0",
        /// 1: purchase not allowed, sale internal.
        BuyNoneSellInternal = "1",
        /// 2: purchase not allowed, sale internal and external.
        BuyNoneSellAny = "2",
        /// 3: purchase internal, sale not allowed.
        BuyInternalSellNone = "3",
        /// 4: purchase internal, sale internal.
        BuyInternalSellInternal = "4",
        /// 5: purchase internal, sale internal and external.
        BuyInternalSellAny = "5",
        /// 6: purchase internal and external, sale not allowed.
        BuyAnySellNone = "6",
        /// 7: purchase internal and external, sale internal.
        BuyAnySellInternal = "7",
        /// 8: purchase internal and external, sale internal and external.
        BuyAnySellAny = "8",
    }
}

code_enum! {
    /// Gültigkeitsdauer Parkett (`code 1`, element version 2, 1 to 5)
    /// [Messages D]: how far a floor order may be dated.
    pub enum FloorValidity {
        /// 1: bis Monatsende.
        MonthEnd = "1",
        /// 2: bis Quartalsende.
        QuarterEnd = "2",
        /// 3: bis Halbjahresende.
        HalfYearEnd = "3",
        /// 4: bis Jahresende.
        YearEnd = "4",
        /// 5: 365 Tage.
        Year = "5",
    }
}

crate::group! {
    /// Parameter Wertpapierorder, group version 4 [Messages D].
    #[derive(Clone, PartialEq, Eq)]
    pub struct OrderParameters {
        /// Region (`code 1`, M: 0, 1, 2).
        region: Region [M],
        /// Wichtige Informationen verpflichtend (`jn`, M): whether an order
        /// names the important information the customer holds.
        information_mandatory: bool [M],
        /// Abweichendes Verrechnungskonto erlaubt (`code 1`, M: 0 to 8).
        clearing_account_rule: ClearingAccountRule [M],
        /// Verrechnungskonto verpflichtend (`jn`, M).
        clearing_account_mandatory: bool [M],
        /// Telefonnummer verpflichtend (`jn`, M).
        phone_mandatory: bool [M],
        /// Zulässige Börsenplätze (`an ..4096`, C): MICs separated by `;`;
        /// empty: no restriction, or no choice of exchange.
        exchanges: Option<An<4096>> [C],
        /// Gültigkeitsdauer XETRA (`num ..3`, O): calendar days.
        xetra_validity_days: Option<Num<3>> [O],
        /// Gültigkeitsdauer Parkett (`code 1`, O: 1 to 5).
        floor_validity: Option<FloorValidity> [O],
        /// Maximal zulässiger Auftragswert (`btg`, O).
        max_order_value: Option<Btg> [O],
        /// Zulässige Limitarten (`an ..99`, M): codes of `B:22F:` TOOR
        /// separated by `;`.
        limit_kinds: An<99> [M],
        /// Zulässige Orderarten (`an ..99`, O): codes of `B:22F:` separated
        /// by `;`; empty: the field must not be used.
        order_kinds: Option<An<99>> [O],
        /// Zulässige Zeitlimits (`an ..99`, M): codes of `B:22F:` TILI
        /// separated by `;`.
        time_limits: An<99> [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// base64 kodiert (`jn`, M): whether the ex-ante PDF of HIWPO is
        /// base64-encoded.
        base64: bool [M],
    }
}

crate::segment! {
    /// Wertpapierorder einreichen, version 5: Messages C.4.1.2.3
    /// "Kundenauftrag".
    pub struct HkwpoV5: "HKWPO" version 5, Request {
        /// Depot (`ktv`, M): identical to `B2:97A:` `SAFE` of the MT 502.
        depot: Ktv [M personal],
        /// Auftragsidentifikation (`an ..99`, O): only when confirming an
        /// order the bank held back; empty on the first submission.
        order_id: Option<OrderId> [O],
        /// Ordernummer (`an ..99`, O): the bank's order number of an order
        /// it held back, if it gave one.
        order_number: Option<OrderId> [O],
        /// Wertpapierorder (`bin ..`, O): MT 502 (erweitert), SRG 2002. On
        /// the first submission, and on a confirmation where "Erneutes
        /// Senden erforderlich" was `J`.
        order: Option<Bytes> [O personal],
        /// Verrechnungskonto (`kti`, C): M if "Verrechnungskonto
        /// verpflichtend" (BPD) = `J`, O otherwise; identical to `B2:97A:`
        /// `CASH`.
        clearing_account: Option<Kti> [C personal],
        /// PRIIPs-Identifikation (`an ..99`, O): from a preceding master
        /// data query.
        priips_id: Option<An<99>> [O],
        /// Link KID/wAI (`txt ..2048`, O): from a preceding master data
        /// query.
        kid_link: Option<Txt<2048>> [O],
        /// Versionsnummer Link KID/wAI (`an ..99`, O).
        kid_version: Option<An<99>> [O],
        /// Maximale Anzahl Einträge (`num ..4`, O, > 0): only if "Eingabe
        /// Anzahl Einträge erlaubt" (BPD) = `J`.
        max_entries: Option<Num<4>> [O nonzero],
        /// Aufsetzpunkt (`an ..35`, C): M if the bank returned a touchdown
        /// point, N otherwise.
        touchdown: Option<Touchdown> [C],
        /// Referenz auf wichtige Informationen (DEG version 2, C, up to 99):
        /// M if "Wichtige Informationen verpflichtend" (BPD) = `J` and the
        /// customer holds important information, N otherwise.
        information: Vec<InformationReference> [C *99],
    }
}

crate::segment! {
    /// Wertpapierordereinreichung bestätigen, version 5: Messages
    /// C.4.1.2.3 "Kreditinstitutsrückmeldung".
    pub struct HiwpoV5: "HIWPO" version 5, Response {
        /// Erneutes Senden erforderlich (`jn`, M).
        resend_required: bool [M],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<OrderId> [O],
        /// Ordernummer (`an ..99`, O).
        order_number: Option<OrderId> [O],
        /// Ordernummer Splitting (`an ..99`, O).
        split_order_number: Option<OrderId> [O],
        /// Wertpapierorderstatus (`code ..2`, element version 2, O: 0 to 11).
        status: Option<OrderStatus> [O],
        /// Auftragsbezogene Informationen (`txt ..2048`, O).
        information: Option<Txt<2048>> [O personal],
        /// Ausführungsanzeige (`bin ..`, C): MT 513, where the order was
        /// executed or partly executed.
        execution_notice: Option<Bytes> [C personal],
        /// Wertpapierabrechnung (`bin ..`, C): MT 515, where the order was
        /// settled.
        settlement: Option<Bytes> [C personal],
        /// Ex-Ante Offenlegung PDF (`bin ..`, O): the cost disclosure,
        /// base64 where the BPD say so.
        ex_ante_costs: Option<Bytes> [O personal],
        /// Zielmarktdaten (DEG version 1, O).
        target_market: Option<TargetMarket> [O],
        /// Wichtige Informationen (DEG version 2, O, up to 99): a new version
        /// the customer must read and confirm.
        important_information: Vec<ImportantInformation> [O *99],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Wertpapierorder Parameter, version 5: Messages C.4.1.2.3
    /// "Bankparameterdaten".
    HiwposV5: "HIWPOS" version 5, OrderParameters
}

family!(
    /// HKWPO, all implemented versions.
    Hkwpo: "HKWPO", V5(HkwpoV5) = 5
);
family!(
    /// HIWPO, all implemented versions.
    Hiwpo: "HIWPO", V5(HiwpoV5) = 5
);
family!(
    /// HIWPOS, all implemented versions.
    Hiwpos: "HIWPOS", V5(HiwposV5) = 5
);
