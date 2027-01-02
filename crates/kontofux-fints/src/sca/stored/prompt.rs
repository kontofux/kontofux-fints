//! The persisted form of what a challenge shows: the TAN prompt, the
//! decoupled prompt, and the Verification of Payee result.
//!
//! ```text
//! prompt fields: 1 'T' | 'D' | 'P', 2 text, 3 HHD_UC, 6 medium, 7 wait in ms, 8 polls left, 9 wait for push,
//!                10 automatic polling, 11 payee check, 12 valid until (YYYYMMDDhhmmss)
//! payee check fields: 1 status 'M' | 'D' | 'C' | 'N' | 'A' | 'P' | 'R' | 'W',
//!                2 actual name, 3 reason, 4 wait in ms, 5 notice,
//!                6 notice structured, 7 report descriptor, 8 report,
//!                9 valid until, 10 interim result (fields 1 to 3) beside 'P'
//! ```

use std::time::Duration;

use crate::payload::{Payload, PayloadFormat};
use crate::persist::{Fields, Found};
use crate::sca::{DecoupledPrompt, PayeeCheck, PayeeStatus, TanPrompt};
use crate::state::StateError;
use crate::types::{Date, SepaDescriptor, Time, Timestamp};

const PROMPT_KIND: u16 = 1;
const PROMPT_TEXT: u16 = 2;
const PROMPT_HHD_UC: u16 = 3;
const PROMPT_MEDIUM: u16 = 6;
const PROMPT_WAIT: u16 = 7;
const PROMPT_POLLS_LEFT: u16 = 8;
const PROMPT_WAIT_FOR_PUSH: u16 = 9;
const PROMPT_AUTOMATIC: u16 = 10;
const PROMPT_PAYEE: u16 = 11;
const PROMPT_VALID_UNTIL: u16 = 12;

const CHECK_STATUS: u16 = 1;
const CHECK_NAME: u16 = 2;
const CHECK_REASON: u16 = 3;
const CHECK_WAIT: u16 = 4;
const CHECK_NOTICE: u16 = 5;
const CHECK_STRUCTURED: u16 = 6;
const CHECK_REPORT_FORMAT: u16 = 7;
const CHECK_REPORT: u16 = 8;
const CHECK_VALID_UNTIL: u16 = 9;
const CHECK_INTERIM: u16 = 10;

/// What a persisted challenge shows the user.
pub(super) enum StoredPrompt {
    Tan(TanPrompt),
    Decoupled(DecoupledPrompt),
    Payee(PayeeCheck),
}

pub(super) fn tan_prompt(prompt: &TanPrompt) -> Vec<u8> {
    let mut fields = Fields::new();
    fields.text(PROMPT_KIND, "T").text(PROMPT_TEXT, &prompt.text);
    if let Some(hhd_uc) = &prompt.hhd_uc {
        fields.bytes(PROMPT_HHD_UC, hhd_uc.clone());
    }
    if let Some(medium) = &prompt.medium {
        fields.text(PROMPT_MEDIUM, medium);
    }
    if let Some(check) = &prompt.payee {
        fields.bytes(PROMPT_PAYEE, check_bytes(check));
    }
    push_valid_until(&mut fields, PROMPT_VALID_UNTIL, prompt.valid_until);
    fields.finish()
}

pub(super) fn decoupled_prompt(prompt: &DecoupledPrompt) -> Vec<u8> {
    let mut fields = Fields::new();
    let wait = millis(prompt.wait);
    fields
        .text(PROMPT_KIND, "D")
        .text(PROMPT_TEXT, &prompt.text)
        .number(PROMPT_WAIT, wait)
        .flag(PROMPT_WAIT_FOR_PUSH, prompt.wait_for_push)
        .flag(PROMPT_AUTOMATIC, prompt.automatic_polling);
    if let Some(polls) = prompt.polls_left {
        fields.number(PROMPT_POLLS_LEFT, u64::from(polls));
    }
    if let Some(check) = &prompt.payee {
        fields.bytes(PROMPT_PAYEE, check_bytes(check));
    }
    push_valid_until(&mut fields, PROMPT_VALID_UNTIL, prompt.valid_until);
    fields.finish()
}

/// The validity of a challenge as one number, `YYYYMMDDhhmmss`.
fn push_valid_until(fields: &mut Fields, id: u16, valid_until: Option<Timestamp>) {
    let Some(until) = valid_until else { return };
    let (date, time) = (until.date(), until.time());
    fields.number(id, timestamp_number(date, time));
}

/// `YYYYMMDDhhmmss` as a number.
#[allow(clippy::arithmetic_side_effects, reason = "a valid date and time: at most 99 991 231 235 959")]
fn timestamp_number(date: Date, time: Time) -> u64 {
    let day = u64::from(date.year()) * 10_000 + u64::from(date.month()) * 100 + u64::from(date.day());
    let clock = u64::from(time.hour()) * 10_000 + u64::from(time.minute()) * 100 + u64::from(time.second());
    day * 1_000_000 + clock
}

fn read_valid_until(found: &Found, id: u16) -> Result<Option<Timestamp>, StateError> {
    let Some(number) = found.number(id)? else { return Ok(None) };
    let (day, clock) = (number / 1_000_000, number % 1_000_000);
    let part = |value: u64| u8::try_from(value % 100).map_err(|_| StateError::Corrupt);
    let year = u16::try_from(day / 10_000).map_err(|_| StateError::Corrupt)?;
    let date = Date::new(year, part(day / 100)?, part(day)?).map_err(|_| StateError::Corrupt)?;
    let time = Time::new(part(clock / 10_000)?, part(clock / 100)?, part(clock)?).map_err(|_| StateError::Corrupt)?;
    Ok(Some(Timestamp::new(date, time)))
}

pub(super) fn payee_prompt(check: &PayeeCheck) -> Vec<u8> {
    Fields::new().text(PROMPT_KIND, "P").bytes(PROMPT_PAYEE, check_bytes(check)).finish()
}

pub(super) fn read_prompt(bytes: &[u8]) -> Result<StoredPrompt, StateError> {
    let found = Found::read(bytes)?;
    let payee = found.bytes(PROMPT_PAYEE)?.map(read_check).transpose()?;
    match found.required_text(PROMPT_KIND)?.as_str() {
        "T" => Ok(StoredPrompt::Tan(TanPrompt {
            text: found.required_text(PROMPT_TEXT)?,
            hhd_uc: found.bytes(PROMPT_HHD_UC)?.map(<[u8]>::to_vec),
            medium: found.text(PROMPT_MEDIUM)?,
            payee,
            valid_until: read_valid_until(&found, PROMPT_VALID_UNTIL)?,
        })),
        "D" => Ok(StoredPrompt::Decoupled(DecoupledPrompt {
            text: found.required_text(PROMPT_TEXT)?,
            wait: Duration::from_millis(found.required_number(PROMPT_WAIT)?),
            polls_left: found
                .number(PROMPT_POLLS_LEFT)?
                .map(u32::try_from)
                .transpose()
                .map_err(|_| StateError::Corrupt)?,
            wait_for_push: found.flag(PROMPT_WAIT_FOR_PUSH)?,
            automatic_polling: found.flag(PROMPT_AUTOMATIC)?,
            payee,
            valid_until: read_valid_until(&found, PROMPT_VALID_UNTIL)?,
        })),
        "P" => payee.map(StoredPrompt::Payee).ok_or(StateError::Corrupt),
        _ => Err(StateError::Corrupt),
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// The persisted form of a Verification of Payee result.
pub(super) fn check_bytes(check: &PayeeCheck) -> Vec<u8> {
    let mut fields = Fields::new();
    push_status(&mut fields, &check.status);
    fields.flag(CHECK_STRUCTURED, check.structured_notice);
    if let Some(notice) = &check.notice {
        fields.text(CHECK_NOTICE, notice);
    }
    if let Some(report) = &check.report {
        if let PayloadFormat::Sepa(descriptor) = report.format() {
            fields.text(CHECK_REPORT_FORMAT, descriptor.as_str());
        }
        fields.bytes(CHECK_REPORT, report.bytes().to_vec());
    }
    push_valid_until(&mut fields, CHECK_VALID_UNTIL, check.valid_until);
    if let Some(interim) = &check.interim {
        let mut nested = Fields::new();
        push_status(&mut nested, interim);
        fields.bytes(CHECK_INTERIM, nested.finish());
    }
    fields.finish()
}

/// The fields of a status: its letter and what belongs to it.
fn push_status(fields: &mut Fields, status: &PayeeStatus) {
    let letter = match status {
        PayeeStatus::Match => "M",
        PayeeStatus::NoDeviationReported { text } => {
            if let Some(text) = text {
                fields.text(CHECK_REASON, text);
            }
            "D"
        }
        PayeeStatus::CloseMatch { actual_name } => {
            if let Some(name) = actual_name {
                fields.text(CHECK_NAME, name);
            }
            "C"
        }
        PayeeStatus::NoMatch => "N",
        PayeeStatus::NotApplicable { reason } => {
            if let Some(reason) = reason {
                fields.text(CHECK_REASON, reason);
            }
            "A"
        }
        PayeeStatus::Pending { wait } => {
            fields.number(CHECK_WAIT, millis(*wait));
            "P"
        }
        PayeeStatus::SeeReport => "R",
        PayeeStatus::Waived => "W",
    };
    fields.text(CHECK_STATUS, letter);
}

fn read_status(found: &Found) -> Result<PayeeStatus, StateError> {
    Ok(match found.required_text(CHECK_STATUS)?.as_str() {
        "M" => PayeeStatus::Match,
        "D" => PayeeStatus::NoDeviationReported { text: found.text(CHECK_REASON)? },
        "C" => PayeeStatus::CloseMatch { actual_name: found.text(CHECK_NAME)? },
        "N" => PayeeStatus::NoMatch,
        "A" => PayeeStatus::NotApplicable { reason: found.text(CHECK_REASON)? },
        "P" => PayeeStatus::Pending { wait: Duration::from_millis(found.required_number(CHECK_WAIT)?) },
        "R" => PayeeStatus::SeeReport,
        "W" => PayeeStatus::Waived,
        _ => return Err(StateError::Corrupt),
    })
}

/// The interim result of a check of `status`: absent in what an earlier
/// version stored, and only a result, of a check that still goes on.
fn read_interim(found: &Found, status: &PayeeStatus) -> Result<Option<PayeeStatus>, StateError> {
    let Some(bytes) = found.bytes(CHECK_INTERIM)? else { return Ok(None) };
    let interim = read_status(&Found::read(bytes)?)?;
    let is_result = !matches!(interim, PayeeStatus::Pending { .. } | PayeeStatus::SeeReport | PayeeStatus::Waived);
    match status {
        PayeeStatus::Pending { .. } if is_result => Ok(Some(interim)),
        _ => Err(StateError::Corrupt),
    }
}

/// Reads a persisted Verification of Payee result.
pub(super) fn read_check(bytes: &[u8]) -> Result<PayeeCheck, StateError> {
    let found = Found::read(bytes)?;
    let status = read_status(&found)?;
    let format = match found.text(CHECK_REPORT_FORMAT)? {
        Some(descriptor) => PayloadFormat::Sepa(SepaDescriptor::new(&descriptor).map_err(|_| StateError::Corrupt)?),
        None => PayloadFormat::Other,
    };
    Ok(PayeeCheck {
        interim: read_interim(&found, &status)?,
        status,
        notice: found.text(CHECK_NOTICE)?,
        structured_notice: found.flag(CHECK_STRUCTURED)?,
        report: found.bytes(CHECK_REPORT)?.map(|bytes| Payload::new(format, bytes.to_vec())),
        valid_until: read_valid_until(&found, CHECK_VALID_UNTIL)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_payee_result_round_trips() {
        let report = Payload::new(
            PayloadFormat::Sepa(SepaDescriptor::new("urn:iso:std:iso:20022:tech:xsd:pain.002.001.10").unwrap()),
            b"<Document/>".to_vec(),
        );
        let statuses = [
            PayeeStatus::Match,
            PayeeStatus::CloseMatch { actual_name: Some("Erika Mustermann".to_owned()) },
            PayeeStatus::NoMatch,
            PayeeStatus::NotApplicable { reason: None },
            PayeeStatus::Pending { wait: Duration::from_secs(3) },
            PayeeStatus::SeeReport,
            PayeeStatus::Waived,
        ];
        for status in statuses {
            let check = PayeeCheck {
                status,
                notice: Some("Hinweis <b>fett</b>".to_owned()),
                structured_notice: true,
                report: Some(report.clone()),
                valid_until: Some(Timestamp::new(Date::new(2026, 12, 6).unwrap(), Time::new(23, 59, 59).unwrap())),
                interim: None,
            };
            assert_eq!(read_check(&check_bytes(&check)).unwrap(), check);
        }
    }

    fn pending(interim: Option<PayeeStatus>) -> PayeeCheck {
        PayeeCheck {
            status: PayeeStatus::Pending { wait: Duration::from_secs(3) },
            notice: None,
            structured_notice: false,
            report: None,
            valid_until: None,
            interim,
        }
    }

    #[test]
    fn an_interim_result_round_trips() {
        let text = || Some("Erika Mustermann".to_owned());
        let interims = [
            PayeeStatus::Match,
            PayeeStatus::NoDeviationReported { text: text() },
            PayeeStatus::CloseMatch { actual_name: text() },
            PayeeStatus::NoMatch,
            PayeeStatus::NotApplicable { reason: text() },
        ];
        for interim in interims {
            let check = pending(Some(interim));
            assert_eq!(read_check(&check_bytes(&check)).unwrap(), check);
        }
    }

    #[test]
    fn a_check_stored_before_there_were_interim_results_is_read() {
        // As the version before field 10 wrote a check still going on.
        let older =
            Fields::new().number(CHECK_WAIT, 3_000).text(CHECK_STATUS, "P").flag(CHECK_STRUCTURED, false).finish();
        assert_eq!(read_check(&older).unwrap(), pending(None));
        assert_eq!(check_bytes(&pending(None)), older, "without an interim result nothing changed");
    }

    #[test]
    fn an_interim_result_that_cannot_be_is_corrupt() {
        let interim = |status: &str| Fields::new().text(CHECK_STATUS, status).number(CHECK_WAIT, 1).finish();
        let check = |status: &str, interim: Vec<u8>| {
            let mut fields = Fields::new();
            fields.text(CHECK_STATUS, status).number(CHECK_WAIT, 1).flag(CHECK_STRUCTURED, false);
            fields.bytes(CHECK_INTERIM, interim).finish()
        };
        assert!(read_check(&check("P", interim("N"))).is_ok());
        for bytes in [
            // Beside a check that is over.
            check("M", interim("N")),
            check("R", interim("N")),
            // No result.
            check("P", interim("P")),
            check("P", interim("R")),
            check("P", interim("W")),
            check("P", interim("?")),
            check("P", Fields::new().finish()),
        ] {
            assert!(matches!(read_check(&bytes), Err(StateError::Corrupt)), "{:?}", read_check(&bytes));
        }
        assert!(read_check(&check("P", b"no fields".to_vec())).is_err());
    }

    #[test]
    fn a_payee_prompt_without_its_result_is_corrupt() {
        let bytes = Fields::new().text(PROMPT_KIND, "P").finish();
        assert!(matches!(read_prompt(&bytes), Err(StateError::Corrupt)));
    }
}
