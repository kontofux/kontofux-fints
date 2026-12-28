//! Freistellung von Zinserträgen: the exemption orders with which a customer
//! has investment income paid without tax up to an amount
//! ("Freistellungsauftrag") [Messages C.9.1].
//!
//! | Segments | Transaction | Versions | Source |
//! |---|---|---|---|
//! | HKFRD, HIFRD, HIFRDS | list the exemption data | 2, 3, 4 | Messages C.9.1.1 |
//! | HKFRA, HIFRA, HIFRAS | submit an order | 1 | Messages C.9.1.2 |
//! | HKFRN, HIFRNS | change one | 1 | Messages C.9.1.3 |
//! | HKFRL, HIFRLS | delete one | 1 | Messages C.9.1.4 |
//!
//! Version 1 of HKFRD is only in HBCI 2.2, whose amounts are in German
//! marks; it is not implemented.
//!
//! The accounts of an answer mean opposite things: version 2 of HIFRD lists
//! those the order applies to, versions 3 and 4 and HIFRA those it does
//! **not** apply to.
//!
//! No data segment answers HKFRN and HKFRL.

use super::debit::{family, parameters};
use crate::types::{Date, Touchdown};
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::{Btg, Kik, Ktv};

code_enum! {
    /// Familienstand Freistellungsauftrag (`code 1`) [Messages D].
    pub enum MaritalStatusCode {
        /// Ledig.
        Single = "1",
        /// Verheiratet (gemeinsame steuerliche Veranlagung).
        MarriedJointly = "2",
        /// Verheiratet (getrennte steuerliche Veranlagung).
        MarriedSeparately = "3",
        /// Geschieden.
        Divorced = "4",
        /// Dauernd getrennt lebend.
        Separated = "5",
        /// Verwitwet.
        Widowed = "6",
    }
}

code_enum! {
    /// Kennzeichen FSA/NV (`code 1`) [Messages D].
    pub enum ExemptionKindCode {
        /// Freistellungsauftrag.
        Order = "F",
        /// NV-Bescheinigung: the tax office's certificate that the customer
        /// is not assessed ("Nichtveranlagungsbescheinigung").
        Certificate = "N",
    }
}

crate::group! {
    /// Institutsmerkmale [Messages D]: one of the institutions a bank
    /// answers for.
    ///
    /// Wire form: `1:Musterbank`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct Institution {
        /// Institutskennzeichen (`num ..2`, M).
        id: Num<2> [M],
        /// Institutsname (`an ..100`, M).
        name: An<100> [M],
    }
}

crate::group! {
    /// Parameter Freistellungsdaten, version 1 [Messages D], of HIFRDS 3.
    ///
    /// Wire form: `N`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ExemptionListParametersV1 {
        /// Konto-/Depotnummer erlaubt (`jn`, M).
        account_allowed: bool [M],
    }
}

crate::group! {
    /// Parameter Freistellungsdaten, version 2 [Messages D], of HIFRDS 4.
    ///
    /// Wire form: `N:N:N:1:Musterbank`.
    #[derive(Clone, PartialEq, Eq)]
    pub struct ExemptionListParametersV2 {
        /// Konto-/Depotnummer erlaubt (`jn`, M).
        account_allowed: bool [M],
        /// Alle Institute erlaubt (`jn`, M).
        all_institutions_allowed: bool [M],
        /// Eingabe Anzahl Einträge erlaubt (`jn`, M).
        max_entries_allowed: bool [M],
        /// Institutsmerkmale (O, up to 99).
        institutions: Vec<Institution> [O *99],
    }
}

/// Declares versions 2 and 3 of HKFRD, whose elements are the same.
macro_rules! list_request {
    ($(#[$meta:meta])* $name:ident: $id:literal version $version:literal) => {
        crate::segment! {
            $(#[$meta])*
            pub struct $name: $id version $version, Request {
                /// Kreditinstitutskennung (`kik`, O): one of several
                /// institutions the customer has accounts with.
                bank: Option<Kik> [O],
                /// Konto-/Depotnummer (`id`): O in version 2; in version 3 O
                /// if "Konto-/Depotnummer erlaubt" (BPD) = J, N otherwise.
                account_number: Option<An<30>> [C personal],
                /// Jahr der Gültigkeit (`num 4`, O, up to 9): all years if
                /// none is named.
                years: Vec<Num<4>> [O *9],
            }
        }
    };
}

list_request! {
    /// Freistellungsdaten abfragen, version 2: Messages C.9.1.1.1
    /// "Kundenauftrag".
    HkfrdV2: "HKFRD" version 2
}

list_request! {
    /// Freistellungsdaten abfragen, version 3: Messages C.9.1.1.2
    /// "Kundenauftrag".
    HkfrdV3: "HKFRD" version 3
}

crate::segment! {
    /// Freistellungsdaten abfragen, version 4: Messages C.9.1.1.3
    /// "Kundenauftrag".
    pub struct HkfrdV4: "HKFRD" version 4, Request {
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
        /// Institutskennzeichen (`num ..2`, O): one of "Institutsmerkmale"
        /// (BPD).
        institution: Option<Num<2>> [O],
        /// Alle Institute (`jn`, C: O if "Alle Institute erlaubt" (BPD) = J,
        /// N otherwise).
        all_institutions: Option<bool> [C],
        /// Konto-/Depotnummer (`id`, C: O if "Konto-/Depotnummer erlaubt"
        /// (BPD) = J, N otherwise).
        account_number: Option<An<30>> [C personal],
        /// Maximale Anzahl Einträge (`num ..4`, C: > 0, O if "Eingabe Anzahl
        /// Einträge erlaubt" (BPD) = J, N otherwise).
        max_entries: Option<Num<4>> [C nonzero],
        /// Jahr der Gültigkeit (`num 4`, O, up to 9).
        years: Vec<Num<4>> [O *9 compressible],
        /// Aufsetzpunkt (`an ..35`, C: M if the bank returned one).
        touchdown: Option<Touchdown> [C],
    }
}

crate::segment! {
    /// Freistellungsdaten rückmelden, version 2: Messages C.9.1.1.1
    /// "Kreditinstitutsrückmeldung". One per year, or several if the order
    /// changed within the year.
    pub struct HifrdV2: "HIFRD" version 2, Response {
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
        /// Gültig ab (`dat`, M).
        valid_from: Date [M personal],
        /// Gültig bis (`dat`, M).
        valid_to: Option<Date> [M personal tolerated],
        /// Freistellungsbetrag (`btg`, M).
        amount: Btg [M personal],
        /// Restfreistellungsbetrag (`btg`, O).
        remaining: Option<Btg> [O personal],
        /// Einreichungsdatum (`dat`, O).
        submitted: Option<Date> [O personal],
        /// Kontoverbindung (`ktv`, O, up to 99): the accounts the order
        /// applies to.
        accounts: Vec<Ktv> [O *99 personal skippable],
    }
}

crate::segment! {
    /// Freistellungsdaten rückmelden, version 3: Messages C.9.1.1.2
    /// "Kreditinstitutsrückmeldung".
    pub struct HifrdV3: "HIFRD" version 3, Response {
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
        /// Gültig ab (`dat`, M).
        valid_from: Date [M personal],
        /// Gültig bis (`dat`, O): until revoked if absent.
        valid_to: Option<Date> [O personal],
        /// Freistellungsbetrag (`btg`, M).
        amount: Btg [M personal],
        /// Familienstand Freistellungsauftrag (`code 1`, O).
        marital_status: Option<MaritalStatusCode> [O personal],
        /// Restfreistellungsbetrag (`btg`, O).
        remaining: Option<Btg> [O personal],
        /// Inanspruchnahme (`btg`, O): what was used of the amount.
        used: Option<Btg> [O personal],
        /// Einreichungsdatum (`dat`, O).
        submitted: Option<Date> [O personal],
        /// Auftragsidentifikation (`an ..99`, O): needed to change or delete
        /// the order.
        order_id: Option<An<99>> [O personal],
        /// Kontoverbindung (`ktv`, O, any number): the accounts the order
        /// does not apply to.
        accounts: Vec<Ktv> [O personal skippable],
    }
}

crate::segment! {
    /// Freistellungsdaten rückmelden, version 4: Messages C.9.1.1.3
    /// "Kreditinstitutsrückmeldung".
    pub struct HifrdV4: "HIFRD" version 4, Response {
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
        /// Institutskennzeichen (`num ..2`, O).
        institution: Option<Num<2>> [O],
        /// Kennzeichen FSA/NV (`code 1`, M).
        kind: ExemptionKindCode [M personal],
        /// Gültig ab (`dat`, M).
        valid_from: Date [M personal],
        /// Gültig bis (`dat`, O): until revoked if absent.
        valid_to: Option<Date> [O personal],
        /// Freistellungsbetrag (`btg`, C: M if "Kennzeichen FSA/NV" = F, N
        /// otherwise).
        amount: Option<Btg> [C personal],
        /// Familienstand Freistellungsauftrag (`code 1`, O).
        marital_status: Option<MaritalStatusCode> [O personal],
        /// Restfreistellungsbetrag (`btg`, O).
        remaining: Option<Btg> [O personal],
        /// Inanspruchnahme (`btg`, O).
        used: Option<Btg> [O personal],
        /// Ordnungsnummer Finanzamt (`an ..16`, O): of the certificate.
        tax_office_number: Option<An<16>> [O personal],
        /// Einreichungsdatum (`dat`, O).
        submitted: Option<Date> [O personal],
        /// Auftragsidentifikation (`an ..99`, O).
        order_id: Option<An<99>> [O personal],
        /// Kontoverbindung (`ktv`, O, any number): the accounts the order
        /// does not apply to.
        accounts: Vec<Ktv> [O personal skippable],
    }
}

parameters! {
    /// Freistellungsdaten Parameter, version 3: Messages C.9.1.1.2
    /// "Bankparameterdaten".
    HifrdsV3: "HIFRDS" version 3, ExemptionListParametersV1
}

parameters! {
    /// Freistellungsdaten Parameter, version 4: Messages C.9.1.1.3
    /// "Bankparameterdaten".
    HifrdsV4: "HIFRDS" version 4, ExemptionListParametersV2
}

crate::v3::segment::parameters::parameter_segment! {
    /// Freistellungsdaten Parameter, version 2: Messages C.9.1.1.1
    /// "Bankparameterdaten".
    HifrdsV2: "HIFRDS" version 2
}

crate::v3::segment::parameters::parameter_segment! {
    /// Freistellungsauftrag anlegen Parameter, version 1: Messages C.9.1.2
    /// "Bankparameterdaten".
    HifrasV1: "HIFRAS" version 1
}

crate::v3::segment::parameters::parameter_segment! {
    /// Freistellungsdaten ändern Parameter, version 1: Messages C.9.1.3
    /// "Bankparameterdaten".
    HifrnsV1: "HIFRNS" version 1
}

crate::v3::segment::parameters::parameter_segment! {
    /// Freistellungsdaten löschen Parameter, version 1: Messages C.9.1.4
    /// "Bankparameterdaten".
    HifrlsV1: "HIFRLS" version 1
}

/// "Einverständnis des Partners" is mandatory for a joint assessment and
/// not allowed otherwise.
fn partner(status: MaritalStatusCode, consent: Option<bool>) -> Result<(), Violation> {
    match (status == MaritalStatusCode::MarriedJointly, consent) {
        (true, None) => Err(Violation::missing("partner_consent")),
        (false, Some(_)) => Err(Violation::not_allowed("partner_consent")),
        _ => Ok(()),
    }
}

crate::segment! {
    /// Freistellungsauftrag anlegen, version 1: Messages C.9.1.2
    /// "Kundenauftrag".
    pub struct HkfraV1: "HKFRA" version 1, Request, check = create_rules {
        /// Kreditinstitutskennung (`kik`, O).
        bank: Option<Kik> [O],
        /// Gültig ab (`dat`, M).
        valid_from: Date [M personal],
        /// Gültig bis (`dat`, O): until revoked if absent.
        valid_to: Option<Date> [O personal],
        /// Freistellungsbetrag (`btg`, M).
        amount: Btg [M personal],
        /// Familienstand Freistellungsauftrag (`code 1`, M).
        marital_status: MaritalStatusCode [M personal],
        /// Einverständnis des Partners (`jn`, C: M if the marital status is
        /// 2, N otherwise): `J` says that the partner agrees.
        partner_consent: Option<bool> [C personal],
    }
}

fn create_rules(order: &HkfraV1, _: Direction) -> Result<(), Violation> {
    partner(order.marital_status, order.partner_consent)
}

crate::segment! {
    /// Einreichung Freistellungsauftrag bestätigen, version 1: Messages
    /// C.9.1.2 "Kreditinstitutsrückmeldung".
    pub struct HifraV1: "HIFRA" version 1, Response {
        /// Auftragsidentifikation (`an ..99`, O): otherwise the list names
        /// it.
        order_id: Option<An<99>> [O personal],
        /// Freistellungsbetrag (`btg`, O).
        amount: Option<Btg> [O personal],
        /// Kontoverbindung (`ktv`, O, any number): the accounts the order
        /// does not apply to.
        accounts: Vec<Ktv> [O personal skippable],
    }
}

crate::segment! {
    /// Freistellungsdaten ändern, version 1: Messages C.9.1.3
    /// "Kundenauftrag".
    pub struct HkfrnV1: "HKFRN" version 1, Request, check = change_rules {
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Gültig ab (`dat`, C: M if "Gültig bis" is absent, O otherwise).
        valid_from: Option<Date> [C personal],
        /// Gültig bis (`dat`, O).
        valid_to: Option<Date> [O personal],
        /// Freistellungsbetrag (`btg`, O).
        amount: Option<Btg> [O personal],
        /// Einreichungsdatum (`dat`, O).
        submitted: Option<Date> [O personal],
        /// Familienstand Freistellungsauftrag (`code 1`, M).
        marital_status: MaritalStatusCode [M personal],
        /// Einverständnis des Partners (`jn`, C, as in HKFRA).
        partner_consent: Option<bool> [C personal],
        /// Auftragsidentifikation (`an ..99`, M): the order to change.
        order_id: An<99> [M personal],
    }
}

fn change_rules(order: &HkfrnV1, _: Direction) -> Result<(), Violation> {
    if order.valid_from.is_none() && order.valid_to.is_none() {
        return Err(Violation::missing("valid_from"));
    }
    partner(order.marital_status, order.partner_consent)
}

crate::segment! {
    /// Freistellungsdaten löschen, version 1: Messages C.9.1.4
    /// "Kundenauftrag". The data of the order as it is, for the bank to
    /// check.
    pub struct HkfrlV1: "HKFRL" version 1, Request, check = delete_rules {
        /// Kreditinstitutskennung (`kik`, M).
        bank: Kik [M],
        /// Gültig ab (`dat`, M).
        valid_from: Date [M personal],
        /// Gültig bis (`dat`, O).
        valid_to: Option<Date> [O personal],
        /// Freistellungsbetrag (`btg`, O).
        amount: Option<Btg> [O personal],
        /// Einreichungsdatum (`dat`, O).
        submitted: Option<Date> [O personal],
        /// Familienstand Freistellungsauftrag (`code 1`, M).
        marital_status: MaritalStatusCode [M personal],
        /// Einverständnis des Partners (`jn`, C, as in HKFRA).
        partner_consent: Option<bool> [C personal],
        /// Auftragsidentifikation (`an ..99`, M): the order to delete.
        order_id: An<99> [M personal],
    }
}

fn delete_rules(order: &HkfrlV1, _: Direction) -> Result<(), Violation> {
    partner(order.marital_status, order.partner_consent)
}

family! {
    /// HKFRD, all implemented versions.
    Hkfrd: "HKFRD" { V2(HkfrdV2) = 2, V3(HkfrdV3) = 3, V4(HkfrdV4) = 4 }
}

family! {
    /// HIFRD, all implemented versions.
    Hifrd: "HIFRD" { V2(HifrdV2) = 2, V3(HifrdV3) = 3, V4(HifrdV4) = 4 }
}

family! {
    /// HIFRDS, all implemented versions.
    Hifrds: "HIFRDS" { V2(HifrdsV2) = 2, V3(HifrdsV3) = 3, V4(HifrdsV4) = 4 }
}

family! {
    /// HKFRA, all implemented versions.
    Hkfra: "HKFRA" { V1(HkfraV1) = 1 }
}

family! {
    /// HIFRA, all implemented versions.
    Hifra: "HIFRA" { V1(HifraV1) = 1 }
}

family! {
    /// HIFRAS, all implemented versions.
    Hifras: "HIFRAS" { V1(HifrasV1) = 1 }
}

family! {
    /// HKFRN, all implemented versions.
    Hkfrn: "HKFRN" { V1(HkfrnV1) = 1 }
}

family! {
    /// HIFRNS, all implemented versions.
    Hifrns: "HIFRNS" { V1(HifrnsV1) = 1 }
}

family! {
    /// HKFRL, all implemented versions.
    Hkfrl: "HKFRL" { V1(HkfrlV1) = 1 }
}

family! {
    /// HIFRLS, all implemented versions.
    Hifrls: "HIFRLS" { V1(HifrlsV1) = 1 }
}
