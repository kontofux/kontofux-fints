//! [Formals B.4.2] `dat`, `vdat` and `tim`.

use kontofux_fints::types::{Date, Time};
use kontofux_fints::v3::segment::element::{ElementError, VirtualDate};

use super::{decodes, encodes, refused, rejects};

#[test]
fn dat_is_jjjjmmtt_and_must_exist() {
    // [Formals B.4.2] "Datum dat num 8, JJJJMMTT gemäß ISO 8601. Erlaubt sind
    // alle existenten Datumsangaben."
    decodes(b"20020701", Date::new(2002, 7, 1).unwrap());
    decodes(b"20240229", Date::new(2024, 2, 29).unwrap());
    rejects::<Date>(b"20020230", ElementError::OutOfRange);
    rejects::<Date>(b"20260431", ElementError::OutOfRange);
    rejects::<Date>(b"2002071", ElementError::WrongLength { expected: 8 });
    refused::<Date>(b"2002-7-1");
    encodes(&Date::new(2026, 12, 4).unwrap(), b"20261204");
}

#[test]
fn vdat_allows_day_31_in_every_month() {
    // [Formals B.4.2] "Virtuelles Datum: Unabhängig vom Monat sind jeweils 31
    // Tage möglich (z. B. 31.04.)"
    decodes(b"20260431", VirtualDate::new(2026, 4, 31).unwrap());
    decodes(b"20260231", VirtualDate::new(2026, 2, 31).unwrap());
    rejects::<VirtualDate>(b"20260432", ElementError::OutOfRange);
    rejects::<VirtualDate>(b"20261301", ElementError::OutOfRange);
    encodes(&VirtualDate::new(2026, 4, 31).unwrap(), b"20260431");
}

#[test]
fn tim_is_hhmmss() {
    // [Formals B.4.2] "Uhrzeit tim dig 6, hhmmss gemäß ISO 8601. Gültige
    // Uhrzeit."
    decodes(b"102044", Time::new(10, 20, 44).unwrap());
    decodes(b"000000", Time::new(0, 0, 0).unwrap());
    rejects::<Time>(b"240000", ElementError::OutOfRange);
    rejects::<Time>(b"126000", ElementError::OutOfRange);
    rejects::<Time>(b"10204", ElementError::WrongLength { expected: 6 });
    encodes(&Time::new(7, 5, 9).unwrap(), b"070509");
}
