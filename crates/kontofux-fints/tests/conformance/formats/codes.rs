//! [Formals B.4.2] `code`: only the listed values. Each code list is checked
//! against its table in the specification, and one list end to end through
//! the codec.

use std::fmt::Debug;

use kontofux_fints::types::Language;
use kontofux_fints::types::TanMethodId;
use kontofux_fints::v3::segment::admin::{SyncMode, SystemStatus};
use kontofux_fints::v3::segment::element::{Element, ElementError};
use kontofux_fints::v3::segment::parameters::{CommunicationService, Filter, LimitKind, SecurityClass, UpdUsage};
use kontofux_fints::v3::segment::pintan::{
    AccountRequirement, InitMode, MultiTanTiming, OrderHashMethod, ProcessVariant, Requirement, TanFormat,
    TanMediumClass, TanMediumKind, TanMediumStatus, TanProcess, TanUsageOption,
};
use kontofux_fints::v3::segment::security::{
    CertificateKind, Compression, KeyKind, SecurityArea, SecurityFunction, SecurityMethodCode, SecurityParty,
    SecurityRole, TimestampKind,
};

use super::{decodes, encodes, rejects};

/// The wire values of a code list, in the order of the specification.
fn codes<T: Copy>(table: &[(T, &'static str)]) -> Vec<&'static str> {
    table.iter().map(|(_, code)| *code).collect()
}

/// Every value of the list decodes and encodes as its code.
fn round_trips<T: Element + Copy + PartialEq + Debug>(table: &[(T, &'static str)]) {
    for (value, code) in table {
        decodes(code.as_bytes(), *value);
        encodes(value, code.as_bytes());
    }
}

#[test]
fn the_code_lists_match_the_specification() {
    assert_eq!(codes(SyncMode::CODES), ["0", "1", "2"], "Formals G Synchronisierungsmodus");
    assert_eq!(codes(SystemStatus::CODES), ["0", "1"], "Formals G Kundensystem-Status");
    assert_eq!(codes(UpdUsage::CODES), ["0", "1"], "Formals G UPD-Verwendung");
    assert_eq!(codes(LimitKind::CODES), ["E", "T", "W", "M", "Z"], "Formals G Limitart");
    assert_eq!(codes(CommunicationService::CODES), ["1", "2", "3"], "Formals G Kommunikationsdienst");
    assert_eq!(codes(Filter::CODES), ["MIM", "UUE"], "HBCI G Filterfunktion");
    assert_eq!(codes(SecurityClass::CODES), ["0", "1", "2", "3", "4"], "Formals G Sicherheitsklasse");
    assert_eq!(codes(SecurityMethodCode::CODES), ["DDV", "RAH", "RDH", "PIN"], "Formals G Sicherheitsverfahren");
    assert_eq!(codes(SecurityArea::CODES), ["1", "2"], "HBCI G Bereich der Sicherheitsapplikation");
    assert_eq!(codes(SecurityRole::CODES), ["1", "3", "4"], "HBCI G Rolle des Sicherheitslieferanten");
    assert_eq!(codes(SecurityParty::CODES), ["1", "2"], "HBCI G Sicherheitsidentifikation");
    assert_eq!(codes(TimestampKind::CODES), ["1", "6"], "HBCI G Datum- und Zeitbezeichner");
    assert_eq!(codes(KeyKind::CODES), ["D", "S", "V"], "HBCI G Schlüsselart");
    assert_eq!(codes(CertificateKind::CODES), ["1", "2", "3"], "HBCI G Zertifikatstyp");
    assert_eq!(codes(Compression::CODES), ["0", "1", "2", "3", "4", "5", "6", "7", "999"], "HBCI G Komprimierung");
    assert_eq!(codes(TanProcess::CODES), ["1", "2", "3", "4", "S"], "PINTAN D TAN-Prozess #2");
    assert_eq!(codes(ProcessVariant::CODES), ["1", "2"], "PINTAN D TAN-Prozess #1 (method)");
    assert_eq!(codes(OrderHashMethod::CODES), ["0", "1", "2"], "PINTAN D Auftrags-Hashwertverfahren");
    assert_eq!(codes(TanFormat::CODES), ["1", "2"], "PINTAN D Erlaubtes Format");
    assert_eq!(codes(MultiTanTiming::CODES), ["1", "2", "3", "4"], "PINTAN D TAN Zeit- und Dialogbezug");
    assert_eq!(codes(Requirement::CODES), ["0", "1", "2"], "PINTAN D ... erforderlich");
    assert_eq!(codes(AccountRequirement::CODES), ["0", "2"], "PINTAN D Auftraggeberkonto erforderlich");
    assert_eq!(codes(InitMode::CODES), ["00", "01", "02"], "PINTAN D Initialisierungsmodus");
    assert_eq!(codes(TanMediumKind::CODES), ["0", "1", "2"], "PINTAN D TAN-Medium-Art #2");
    assert_eq!(codes(TanMediumClass::CODES), ["A", "L", "G", "M", "S", "B"], "PINTAN D TAN-Medium-Klasse #4");
    assert_eq!(codes(TanMediumStatus::CODES), ["1", "2", "3", "4"], "PINTAN D Status");
    assert_eq!(codes(TanUsageOption::CODES), ["0", "1", "2"], "PINTAN D TAN-Einsatzoption");
}

#[test]
fn a_code_decodes_to_its_value_and_back() {
    // [Formals B.4.2] code
    round_trips(SyncMode::CODES);
    round_trips(TanProcess::CODES);
    round_trips(InitMode::CODES);
    round_trips(TanMediumClass::CODES);
}

#[test]
fn a_code_outside_the_list_is_refused() {
    // [Formals B.4.2] "Es sind nur die jeweils aufgeführten Werte zulässig."
    rejects::<SyncMode>(b"3", ElementError::UnknownCode);
    rejects::<TanProcess>(b"5", ElementError::UnknownCode);
    rejects::<TanProcess>(b"s", ElementError::UnknownCode);
    rejects::<InitMode>(b"0", ElementError::UnknownCode);
}

#[test]
fn the_dialog_language_is_0_to_3() {
    // [Formals G "Dialogsprache"] 0 Standard, 1 Deutsch, 2 Englisch, 3
    // Französisch.
    decodes(b"0", Language::BankDefault);
    decodes(b"1", Language::German);
    decodes(b"2", Language::English);
    decodes(b"3", Language::French);
    rejects::<Language>(b"4", ElementError::UnknownCode);
    encodes(&Language::German, b"1");
}

#[test]
fn the_security_function_covers_hbci_and_pin_tan() {
    // [PINTAN D "Sicherheitsfunktion, kodiert"]: 1, 2, 4, 900 to 997, 998,
    // 999.
    decodes(b"1", SecurityFunction::NonRepudiation);
    decodes(b"2", SecurityFunction::Authentication);
    decodes(b"4", SecurityFunction::Encryption);
    decodes(b"998", SecurityFunction::Cleartext);
    decodes(b"999", SecurityFunction::PinTan(TanMethodId::ONE_STEP));
    decodes(b"912", SecurityFunction::PinTan(TanMethodId::new(912).unwrap()));
    rejects::<SecurityFunction>(b"3", ElementError::UnknownCode);
    rejects::<SecurityFunction>(b"899", ElementError::UnknownCode);
    encodes(&SecurityFunction::Cleartext, b"998");
}
