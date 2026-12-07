//! Zwei-Schritt-TAN-Einreichung: HKTAN and HITAN in versions 6 and 7
//! (PINTAN B.5.1, B.5.2).
//!
//! The conditional elements depend on the TAN process. The codec enforces
//! them when writing ([`EncodeError::Missing`](crate::v3::segment::EncodeError::Missing),
//! [`EncodeError::NotAllowed`](crate::v3::segment::EncodeError::NotAllowed)):
//!
//! | Element | Process 1 | 2 | 3 | 4 | S (version 7) |
//! |---|---|---|---|---|---|
//! | Segmentkennung | M | O | O | M with SCA, O | O |
//! | Auftragsreferenz | O | M | M | O | M |
//! | Weitere TAN folgt | M | M | N | N | M |
//! | Auftrag stornieren | N | O | N | N | N |
//! | Challenge-Klasse | M if required | N | N | N | N |
//!
//! HITAN: the order reference is M for processes 2, 3, 4 and S; the
//! challenge is M for 1, 3 and 4. A dialog initialisation answered without
//! strong authentication carries the filler values `noref` and
//! `nochallenge`, which a client ignores (PINTAN B.4.3.3).

use super::TanProcess;
use crate::types::{Date, SegmentId, TanMediumName, Time};
use crate::v3::segment::element::{An, Bin, Bytes, Num, Token};
use crate::v3::segment::field::{Direction, Violation};
use crate::v3::segment::group::Kti;

crate::group! {
    /// Parameter Challenge-Klasse (PINTAN D): up to 9 parameters of the
    /// challenge class, process variant 1 only.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ChallengeClassParameters(pub Vec<An<999>>) [M *9];
}

crate::group! {
    /// Antwort HHD_UC (PINTAN D): what a bidirectional chipTAN reader returned.
    #[derive(Clone, PartialEq, Eq)]
    pub struct HhdUcResponse {
        /// ATC (`an ..5`, M).
        atc: An<5> [M],
        /// Application Cryptogram AC (`bin ..256`, M).
        application_cryptogram: Bin<256> [M],
        /// EF_ID Data (`bin ..256`, M).
        ef_id_data: Bin<256> [M],
        /// CVR (`bin ..256`, M).
        cvr: Bin<256> [M],
        /// Versionsinfo der chipTAN-Applikation (`bin ..256`, M).
        version: Bin<256> [M],
    }
}

crate::group! {
    /// Gültigkeitsdatum und -uhrzeit für Challenge (PINTAN D): until when a TAN
    /// for the challenge is accepted.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub struct ChallengeValidity {
        /// Datum (`dat`, M).
        date: Date [M],
        /// Uhrzeit (`tim`, M).
        time: Time [M],
    }
}

crate::segment! {
    /// Zwei-Schritt-TAN-Einreichung, version 6: PINTAN B.5.1 a. TAN processes
    /// 1 to 4; `S` is refused.
    pub struct HktanV6: "HKTAN" version 6, Request, check = hktan6_rules {
        /// TAN-Prozess (`code 1`, M: 1, 2, 3, 4).
        process: TanProcess [M],
        /// Segmentkennung (`an ..6`, C): the segment the TAN is for, `HKIDN`
        /// in a dialog initialisation.
        segment: Option<SegmentId> [C],
        /// Kontoverbindung international Auftraggeber (`kti`, C).
        account: Option<Kti> [C personal],
        /// Auftrags-Hashwert (`bin ..256`, C).
        order_hash: Option<Bin<256>> [C],
        /// Auftragsreferenz (`an ..35`, C).
        order_reference: Option<Token<35>> [C],
        /// Weitere TAN folgt (`jn`, C).
        more_tans: Option<bool> [C],
        /// Auftrag stornieren (`jn`, C).
        cancel: Option<bool> [C],
        /// SMS-Abbuchungskonto (`kti`, C).
        sms_account: Option<Kti> [C personal],
        /// Challenge-Klasse (`num ..2`, C).
        challenge_class: Option<Num<2>> [C],
        /// Parameter Challenge-Klasse (C).
        challenge_parameters: Option<ChallengeClassParameters> [C],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C).
        medium: Option<TanMediumName> [C],
        /// Antwort HHD_UC (C).
        hhd_uc: Option<HhdUcResponse> [C],
    }
}

crate::segment! {
    /// Zwei-Schritt-TAN-Einreichung, version 7: PINTAN B.5.2 a. Adds TAN
    /// process `S`, the status request of a decoupled approval.
    pub struct HktanV7: "HKTAN" version 7, Request, check = hktan7_rules {
        /// TAN-Prozess (`code 1`, M: 1, 2, 3, 4, S).
        process: TanProcess [M],
        /// Segmentkennung (`an ..6`, C).
        segment: Option<SegmentId> [C],
        /// Kontoverbindung international Auftraggeber (`kti`, C).
        account: Option<Kti> [C personal],
        /// Auftrags-Hashwert (`bin ..256`, C).
        order_hash: Option<Bin<256>> [C],
        /// Auftragsreferenz (`an ..35`, C).
        order_reference: Option<Token<35>> [C],
        /// Weitere TAN folgt (`jn`, C).
        more_tans: Option<bool> [C],
        /// Auftrag stornieren (`jn`, C).
        cancel: Option<bool> [C],
        /// SMS-Abbuchungskonto (`kti`, C).
        sms_account: Option<Kti> [C personal],
        /// Challenge-Klasse (`num ..2`, C).
        challenge_class: Option<Num<2>> [C],
        /// Parameter Challenge-Klasse (C).
        challenge_parameters: Option<ChallengeClassParameters> [C],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C).
        medium: Option<TanMediumName> [C],
        /// Antwort HHD_UC (C).
        hhd_uc: Option<HhdUcResponse> [C],
    }
}

crate::segment! {
    /// Zwei-Schritt-TAN-Einreichung Rückmeldung, version 6: PINTAN B.5.1 b.
    pub struct HitanV6: "HITAN" version 6, Response, check = hitan6_rules {
        /// TAN-Prozess (`code 1`, M: 1, 2, 3, 4).
        process: TanProcess [M],
        /// Auftrags-Hashwert (`bin ..256`, C): as sent in HKTAN.
        order_hash: Option<Bin<256>> [C],
        /// Auftragsreferenz (`an ..35`, C).
        order_reference: Option<Token<35>> [C],
        /// Challenge (`an ..2048`, C): shown to the user unchanged.
        challenge: Option<An<2048>> [C],
        /// Challenge HHD_UC (`bin ..`, O): data for an optical or USB reader.
        challenge_hhd_uc: Option<Bytes> [O],
        /// Gültigkeitsdatum und -uhrzeit für Challenge (O).
        valid_until: Option<ChallengeValidity> [O],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C).
        medium: Option<TanMediumName> [C],
    }
}

crate::segment! {
    /// Zwei-Schritt-TAN-Einreichung Rückmeldung, version 7: PINTAN B.5.2 b.
    /// With a decoupled method the challenge holds the instructions for the
    /// user.
    pub struct HitanV7: "HITAN" version 7, Response, check = hitan7_rules {
        /// TAN-Prozess (`code 1`, M: 1, 2, 3, 4, S).
        process: TanProcess [M],
        /// Auftrags-Hashwert (`bin ..256`, C).
        order_hash: Option<Bin<256>> [C],
        /// Auftragsreferenz (`an ..35`, C).
        order_reference: Option<Token<35>> [C],
        /// Challenge (`an ..2048`, C).
        challenge: Option<An<2048>> [C],
        /// Challenge HHD_UC (`bin ..`, O).
        challenge_hhd_uc: Option<Bytes> [O],
        /// Gültigkeitsdatum und -uhrzeit für Challenge (O).
        valid_until: Option<ChallengeValidity> [O],
        /// Bezeichnung des TAN-Mediums (`an ..32`, C).
        medium: Option<TanMediumName> [C],
    }
}

/// Which conditional elements of an HKTAN are set, for the rules of the
/// table above.
struct HktanElements {
    process: TanProcess,
    segment: bool,
    order_reference: bool,
    more_tans: bool,
    cancel: bool,
    challenge_class: bool,
}

/// The rules of the table above [PINTAN B.5.1 a), B.5.2 a)], in both
/// directions: the library writes HKTAN, and the test kit's mock bank reads
/// it as strictly. "Segmentkennung M with SCA" for process 4 and
/// "Challenge-Klasse M if required" depend on the bank's parameters and are
/// left to the engine.
fn hktan_rules(elements: &HktanElements) -> Result<(), Violation> {
    use TanProcess::{Four, One, Status, Three, Two};
    let process = elements.process;
    if process == One && !elements.segment {
        return Err(Violation::missing("segment"));
    }
    if matches!(process, Two | Three | Status) && !elements.order_reference {
        return Err(Violation::missing("order_reference"));
    }
    match (process, elements.more_tans) {
        (One | Two | Status, false) => return Err(Violation::missing("more_tans")),
        (Three | Four, true) => return Err(Violation::not_allowed("more_tans")),
        _ => {}
    }
    if process != Two && elements.cancel {
        return Err(Violation::not_allowed("cancel"));
    }
    if process != One && elements.challenge_class {
        return Err(Violation::not_allowed("challenge_class"));
    }
    Ok(())
}

/// The set elements of an HKTAN of either version.
macro_rules! hktan_elements {
    ($hktan:expr) => {
        HktanElements {
            process: $hktan.process,
            segment: $hktan.segment.is_some(),
            order_reference: $hktan.order_reference.is_some(),
            more_tans: $hktan.more_tans.is_some(),
            cancel: $hktan.cancel.is_some(),
            challenge_class: $hktan.challenge_class.is_some() || $hktan.challenge_parameters.is_some(),
        }
    };
}

/// Version 6 knows the processes 1 to 4 only [PINTAN B.5.1 a)].
fn hktan6_rules(hktan: &HktanV6, _: Direction) -> Result<(), Violation> {
    if hktan.process == TanProcess::Status {
        return Err(Violation::invalid("process"));
    }
    hktan_rules(&hktan_elements!(hktan))
}

fn hktan7_rules(hktan: &HktanV7, _: Direction) -> Result<(), Violation> {
    hktan_rules(&hktan_elements!(hktan))
}

/// [PINTAN B.5.1 b), B.5.2 b)] when writing: the order reference is M for
/// processes 2, 3, 4 and S, the challenge for 1, 3 and 4. A bank's answer is
/// read as it comes; the engine decides what a missing element means.
fn hitan_rules(
    process: TanProcess,
    order_reference: bool,
    challenge: bool,
    direction: Direction,
) -> Result<(), Violation> {
    use TanProcess::{Four, One, Status, Three, Two};
    if direction == Direction::Decode {
        return Ok(());
    }
    if matches!(process, Two | Three | Four | Status) && !order_reference {
        return Err(Violation::missing("order_reference"));
    }
    if matches!(process, One | Three | Four) && !challenge {
        return Err(Violation::missing("challenge"));
    }
    Ok(())
}

/// Version 6 knows the processes 1 to 4 only [PINTAN B.5.1 b)].
fn hitan6_rules(hitan: &HitanV6, direction: Direction) -> Result<(), Violation> {
    if hitan.process == TanProcess::Status {
        return Err(Violation::invalid("process"));
    }
    hitan_rules(hitan.process, hitan.order_reference.is_some(), hitan.challenge.is_some(), direction)
}

fn hitan7_rules(hitan: &HitanV7, direction: Direction) -> Result<(), Violation> {
    hitan_rules(hitan.process, hitan.order_reference.is_some(), hitan.challenge.is_some(), direction)
}
