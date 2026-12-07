//! The TAN methods a bank offers: HITANS with the parameters of each
//! two-step method (PINTAN B.5.1 c, B.5.2 c and D "Parameter
//! Zwei-Schritt-TAN-Einreichung", "Verfahrensparameter
//! Zwei-Schritt-Verfahren").

use crate::types::TanMethodId;
use crate::v3::segment::element::{An, Num};
use crate::v3::segment::field::{Direction, Violation};

code_enum! {
    /// TAN-Prozess of a method (PINTAN D, element version 1): its process
    /// variant.
    pub enum ProcessVariant {
        /// Process variant 1.
        One = "1",
        /// Process variant 2.
        Two = "2",
    }
}

code_enum! {
    /// Auftrags-Hashwertverfahren (PINTAN D).
    pub enum OrderHashMethod {
        /// No order hash.
        None = "0",
        /// RIPEMD-160.
        Ripemd160 = "1",
        /// SHA-1.
        Sha1 = "2",
    }
}

code_enum! {
    /// Erlaubtes Format im Zwei-Schritt-Verfahren (PINTAN D).
    pub enum TanFormat {
        /// Numeric.
        Numeric = "1",
        /// Alphanumeric.
        Alphanumeric = "2",
    }
}

code_enum! {
    /// TAN Zeit- und Dialogbezug (PINTAN D): how the TANs of a multi-TAN
    /// order may be entered.
    pub enum MultiTanTiming {
        /// In one dialog only.
        Synchronous = "1",
        /// Also later, in other dialogs.
        Asynchronous = "2",
        /// Both.
        Both = "3",
        /// Not applicable (process variant 1).
        NotApplicable = "4",
    }
}

code_enum! {
    /// Whether an element must, may or must not be sent: SMS-Abbuchungskonto
    /// erforderlich (version 2) and Bezeichnung des TAN-Mediums erforderlich
    /// (PINTAN D).
    pub enum Requirement {
        /// Must not be sent.
        NotAllowed = "0",
        /// May be sent.
        Optional = "1",
        /// Must be sent.
        Required = "2",
    }
}

code_enum! {
    /// Auftraggeberkonto erforderlich (PINTAN D).
    pub enum AccountRequirement {
        /// The ordering account must not be sent in HKTAN.
        NotAllowed = "0",
        /// The ordering account must be sent in HKTAN if the order has one.
        Required = "2",
    }
}

code_enum! {
    /// Initialisierungsmodus (PINTAN D).
    pub enum InitMode {
        /// Clear-text PIN without TAN.
        Cleartext = "00",
        /// Template 01 of the HHD specification: encrypted PIN, no TAN.
        Template01 = "01",
        /// Template 02 of the HHD specification: reserved.
        Template02 = "02",
    }
}

crate::group! {
    /// Verfahrensparameter Zwei-Schritt-Verfahren, element version 6 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct TwoStepMethodV6, check = method6_rules {
        /// Sicherheitsfunktion, kodiert (`code ..3`, M, 900 to 997).
        function: TanMethodId [M],
        /// TAN-Prozess (`code 1`, M).
        process: ProcessVariant [M],
        /// Technische Identifikation TAN-Verfahren (`id`, M).
        technical_id: An<30> [M],
        /// ZKA TAN-Verfahren (`an ..32`, O).
        dk_method: Option<An<32>> [O],
        /// Version ZKA TAN-Verfahren (`an ..10`, O).
        dk_version: Option<An<10>> [O],
        /// Name des Zwei-Schritt-Verfahrens (`an ..30`, M).
        name: An<30> [M public],
        /// Maximale Länge des TAN-Eingabewertes (`num ..2`, M).
        max_tan_len: Num<2> [M],
        /// Erlaubtes Format im Zwei-Schritt-Verfahren (`code 1`, M).
        tan_format: TanFormat [M],
        /// Text zur Belegung des Rückgabewertes (`an ..30`, M).
        return_text: An<30> [M],
        /// Maximale Länge des Rückgabewertes (`num ..4`, M, 1 to 2048).
        max_return_len: Num<4> [M],
        /// Mehrfach-TAN erlaubt (`jn`, M).
        multi_tan: bool [M],
        /// TAN Zeit- und Dialogbezug (`code 1`, M).
        multi_tan_timing: MultiTanTiming [M],
        /// Auftragsstorno erlaubt (`jn`, M).
        cancel_allowed: bool [M],
        /// SMS-Abbuchungskonto erforderlich (`code 1`, M).
        sms_account: Requirement [M],
        /// Auftraggeberkonto erforderlich (`code 1`, M).
        ordering_account: AccountRequirement [M],
        /// Challenge-Klasse erforderlich (`jn`, M).
        challenge_class_required: bool [M],
        /// Challenge strukturiert (`jn`, M).
        challenge_structured: bool [M],
        /// Initialisierungsmodus (`code`, M).
        init_mode: InitMode [M],
        /// Bezeichnung des TAN-Mediums erforderlich (`code 1`, M).
        medium_name: Requirement [M],
        /// Antwort HHD_UC erforderlich (`jn`, M).
        hhd_uc_required: bool [M],
        /// Anzahl unterstützter aktiver TAN-Medien (`num 1`, O).
        active_media: Option<Num<1>> [O],
    }
}

crate::group! {
    /// Verfahrensparameter Zwei-Schritt-Verfahren, element version 7 (PINTAN
    /// D): version 6 plus the decoupled parameters. For a decoupled method ("DK
    /// TAN-Verfahren" `Decoupled` or `DecoupledPush`) the TAN length and format
    /// are not allowed and the polling parameters are.
    #[derive(Clone, PartialEq, Eq)]
    pub struct TwoStepMethodV7, check = method7_rules {
        /// Sicherheitsfunktion, kodiert (`code ..3`, M, 900 to 997).
        function: TanMethodId [M],
        /// TAN-Prozess (`code 1`, M).
        process: ProcessVariant [M],
        /// Technische Identifikation TAN-Verfahren (`id`, M).
        technical_id: An<30> [M],
        /// DK TAN-Verfahren (`an ..32`, O): `HHD`, `HHDUC`, `HHDOPT1`,
        /// `mobileTAN`, `App`, `Decoupled`, `DecoupledPush`.
        dk_method: Option<An<32>> [O],
        /// Version DK TAN-Verfahren (`an ..10`, O).
        dk_version: Option<An<10>> [O],
        /// Name des Zwei-Schritt-Verfahrens (`an ..30`, M).
        name: An<30> [M public],
        /// Maximale Länge des TAN-Eingabewertes (`num ..2`, C: N for decoupled
        /// methods, M otherwise).
        max_tan_len: Option<Num<2>> [O],
        /// Erlaubtes Format im Zwei-Schritt-Verfahren (`code 1`, C: as above).
        tan_format: Option<TanFormat> [O],
        /// Text zur Belegung des Rückgabewertes (`an ..30`, M).
        return_text: An<30> [M],
        /// Maximale Länge des Rückgabewertes (`num ..4`, M, 1 to 2048).
        max_return_len: Num<4> [M],
        /// Mehrfach-TAN erlaubt (`jn`, M).
        multi_tan: bool [M],
        /// TAN Zeit- und Dialogbezug (`code 1`, M).
        multi_tan_timing: MultiTanTiming [M],
        /// Auftragsstorno erlaubt (`jn`, M).
        cancel_allowed: bool [M],
        /// SMS-Abbuchungskonto erforderlich (`code 1`, M).
        sms_account: Requirement [M],
        /// Auftraggeberkonto erforderlich (`code 1`, M).
        ordering_account: AccountRequirement [M],
        /// Challenge-Klasse erforderlich (`jn`, M).
        challenge_class_required: bool [M],
        /// Challenge strukturiert (`jn`, M).
        challenge_structured: bool [M],
        /// Initialisierungsmodus (`code`, M).
        init_mode: InitMode [M],
        /// Bezeichnung des TAN-Mediums erforderlich (`code 1`, M).
        medium_name: Requirement [M],
        /// Antwort HHD_UC erforderlich (`jn`, M).
        hhd_uc_required: bool [M],
        /// Anzahl unterstützter aktiver TAN-Medien (`num 1`, O).
        active_media: Option<Num<1>> [O],
        /// Maximale Anzahl Statusabfragen Decoupled (`num ..3`, C: M for
        /// `Decoupled`, N otherwise; 0 means unlimited).
        max_polls: Option<Num<3>> [O],
        /// Wartezeit vor erster Statusabfrage in seconds (`num ..3`, C: as above).
        first_wait: Option<Num<3>> [O],
        /// Wartezeit vor nächster Statusabfrage in seconds (`num ..3`, C: as
        /// above).
        next_wait: Option<Num<3>> [O],
        /// Manuelle Bestätigung möglich (`jn`, C: O for `Decoupled`, N
        /// otherwise).
        manual_confirmation: Option<bool> [O],
        /// Automatisierte Statusabfragen erlaubt (`jn`, C: as above).
        automatic_polling: Option<bool> [O],
    }
}

crate::group! {
    /// Parameter Zwei-Schritt-TAN-Einreichung, element version 6 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct TwoStepParametersV6 {
        /// Einschritt-Verfahren erlaubt (`jn`, M).
        one_step_allowed: bool [M],
        /// Mehr als ein TAN-pflichtiger Auftrag pro Nachricht erlaubt (`jn`, M).
        multiple_orders: bool [M],
        /// Auftrags-Hashwertverfahren (`code 1`, M).
        order_hash: OrderHashMethod [M],
        /// Verfahrensparameter Zwei-Schritt-Verfahren (M, 1 to 98).
        methods: Vec<TwoStepMethodV6> [M *98 skippable],
    }
}

crate::group! {
    /// Parameter Zwei-Schritt-TAN-Einreichung, element version 7 (PINTAN D).
    #[derive(Clone, PartialEq, Eq)]
    pub struct TwoStepParametersV7 {
        /// Einschritt-Verfahren erlaubt (`jn`, M).
        one_step_allowed: bool [M],
        /// Mehr als ein TAN-pflichtiger Auftrag pro Nachricht erlaubt (`jn`, M).
        multiple_orders: bool [M],
        /// Auftrags-Hashwertverfahren (`code 1`, M).
        order_hash: OrderHashMethod [M],
        /// Verfahrensparameter Zwei-Schritt-Verfahren (M, 1 to 98).
        methods: Vec<TwoStepMethodV7> [M *98 skippable],
    }
}

crate::v3::segment::parameters::parameter_segment! {
    /// Zwei-Schritt-TAN-Einreichung, Parameter, version 6: PINTAN B.5.1 c.
    HitansV6: "HITANS" version 6, TwoStepParametersV6
}

crate::v3::segment::parameters::parameter_segment! {
    /// Zwei-Schritt-TAN-Einreichung, Parameter, version 7: PINTAN B.5.2 c.
    HitansV7: "HITANS" version 7, TwoStepParametersV7
}

/// A two-step method is one of 900 to 997 [PINTAN D "Sicherheitsfunktion,
/// kodiert"]: 999, the one-step method, is not listed in HITANS.
fn two_step(function: TanMethodId) -> Result<(), Violation> {
    if function.is_two_step() { Ok(()) } else { Err(Violation::invalid("function").unusable()) }
}

fn method6_rules(method: &TwoStepMethodV6, _: Direction) -> Result<(), Violation> {
    two_step(method.function)
}

fn method7_rules(method: &TwoStepMethodV7, _: Direction) -> Result<(), Violation> {
    two_step(method.function)
}
