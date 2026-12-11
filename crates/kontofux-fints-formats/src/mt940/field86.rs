//! Field `:86:` of an entry: the structure German banks give it ([DK
//! 8.2.4]), or narrative text where they do not.
//!
//! ```text
//! 105?00SEPA-BASIS-LASTSCHRIFT?109316?20EREF+VERS-2026-11
//! ?21MREF+M-0815?22CRED+DE98ZZZ09999999999?23SVWZ+Beitrag November
//! ```
//!
//! A business transaction code of three digits, then subfields, each `?`
//! and two digits. Line ends are not content: a subfield continues on the
//! next line ([DK 8.2.2] ":86: ... The lines are separated by `<CR><LF>`";
//! [DK 8.2.5]).

use super::keywords::{self, Keyword, Segments};
use crate::diag::{DiagnosticKind, Recorder};
use crate::model::{OtherField, Party};
use crate::swift::lexer::Field;
use crate::types::{Bic, Iban};

/// What a structured field `:86:` says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Structured {
    /// The business transaction code ("Geschäftsvorfallcode", [DK 8.2.6]).
    pub gvc: Option<u16>,
    /// `?00`.
    pub booking_text: Option<String>,
    /// `?10`.
    pub prima_nota: Option<String>,
    /// `?34`.
    pub text_key_extension: Option<u16>,
    /// `?30` to `?33`, without the ultimate party.
    pub counterparty: Party,
    /// `?20` to `?29` and `?60` to `?63`.
    pub remittance: Segments,
    /// What has no other place: unknown subfields, values that cannot be
    /// read or say something else than the one used.
    pub others: Vec<OtherField>,
}

/// The most fields kept in [`Structured::others`]. The numbers of subfields
/// have two digits, so no field with each of them once has more.
const MAX_OTHERS: usize = 100;

impl Structured {
    /// Keeps `value` as the bank sent it, under `name`.
    pub fn keep(&mut self, name: impl Into<String>, value: &str) {
        self.others.extend(text(value).map(|value| OtherField { name: name.into(), value }));
    }
}

/// A field `:86:` of an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Field86 {
    Structured(Box<Structured>),
    /// Narrative text without the structure: its lines.
    Unstructured(Vec<String>),
}

/// Reads field `:86:` of an entry, reporting what it tolerates.
pub(super) fn parse(field: &Field<'_>, recorder: &mut Recorder) -> Field86 {
    let joined = field.joined("");
    let structured = joined.len() >= 3
        && joined.bytes().take(3).all(|byte| byte.is_ascii_digit())
        && matches!(joined.as_bytes().get(3), None | Some(b'?'));
    if !structured {
        let lines = field.lines.iter().map(|line| line.trim()).filter(|line| !line.is_empty());
        return Field86::Unstructured(lines.map(str::to_owned).collect());
    }
    let mut parsed = Structured { gvc: joined.get(..3).and_then(|code| code.parse().ok()), ..Structured::default() };
    let mut remittance: Vec<(u8, &str)> = Vec::new();
    let (mut name, mut name_continued) = (None, None);
    for (number, value) in subfields(joined.get(3..).unwrap_or("")) {
        match number {
            0 => parsed.booking_text = text(value),
            10 => parsed.prima_nota = text(value),
            20..=29 | 60..=63 => remittance.push((number, value)),
            30 => bank(value, &mut parsed.counterparty, field.line, recorder),
            31 => account(value, &mut parsed.counterparty, field.line, recorder),
            32 => name = Some(value),
            33 => name_continued = Some(value),
            34 => {
                parsed.text_key_extension = text_key(value, field.line, recorder);
                if parsed.text_key_extension.is_none() {
                    parsed.keep("?34", value);
                }
            }
            _ => {
                recorder.report(DiagnosticKind::UnknownField, Some(field.line), format!(":86:?{number:02}"));
                parsed.keep(format!("?{number:02}"), value);
            }
        }
    }
    // [DK 8.2.4] ?32-?33: the name in two subfields of 27 characters.
    let full_name = [name, name_continued].into_iter().flatten().collect::<String>();
    parsed.counterparty.name = text(&full_name);
    // Subfields 60 to 63 continue 20 to 29; the numbers give the order.
    remittance.sort_by_key(|(number, _)| *number);
    let values: Vec<&str> = remittance.iter().map(|(_, value)| *value).collect();
    parsed.remittance = keywords::segments(&values, |identifier| {
        recorder.report(DiagnosticKind::UnknownField, Some(field.line), format!(":86:{identifier}"));
    });
    account_from_keywords(&mut parsed, field.line, recorder);
    if parsed.others.len() > MAX_OTHERS {
        recorder.report(DiagnosticKind::UnknownField, Some(field.line), ":86:");
        parsed.others.truncate(MAX_OTHERS);
        parsed.others.shrink_to_fit();
    }
    Field86::Structured(Box::new(parsed))
}

/// Banks name the counterparty's account with `IBAN+` and `BIC+` as well:
/// they fill what `?31` and `?30` lack, also beside an old account number
/// and bank code there. A value that says something else than the one used,
/// or that is not valid, is kept as it is.
fn account_from_keywords(parsed: &mut Structured, line: u32, recorder: &mut Recorder) {
    if let Some(value) = parsed.remittance.first(Keyword::Iban).map(str::to_owned) {
        let party = &mut parsed.counterparty;
        let used = match Iban::parse(&value) {
            Ok(iban) => *party.iban.get_or_insert_with(|| iban.clone()) == iban,
            Err(_) if is_number(&value) => *party.account_number.get_or_insert_with(|| value.clone()) == value,
            Err(_) => {
                recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":86:IBAN+");
                false
            }
        };
        if !used {
            parsed.keep(Keyword::Iban.name(), &value);
        }
    }
    if let Some(value) = parsed.remittance.first(Keyword::Bic).map(str::to_owned) {
        let party = &mut parsed.counterparty;
        let used = match Bic::parse(&value) {
            Ok(bic) => *party.bic.get_or_insert_with(|| bic.clone()) == bic,
            Err(_) if is_number(&value) => *party.bank_code.get_or_insert_with(|| value.clone()) == value,
            Err(_) => {
                recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":86:BIC+");
                false
            }
        };
        if !used {
            parsed.keep(Keyword::Bic.name(), &value);
        }
    }
    let repeated: Vec<(Keyword, String)> =
        parsed.remittance.repeated().into_iter().map(|(keyword, value)| (keyword, value.to_owned())).collect();
    for (keyword, value) in repeated {
        parsed.keep(keyword.name(), &value);
    }
}

/// Whether `value` is an old account number or bank code: digits only.
fn is_number(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_digit())
}

/// The subfields of the text after the business transaction code: their
/// numbers and values, in document order. A subfield starts at `?` and two
/// digits; a `?` without them is text.
fn subfields(text: &str) -> Vec<(u8, &str)> {
    let bytes = text.as_bytes();
    let starts: Vec<usize> = (0..bytes.len())
        .filter(|&index| {
            matches!(bytes.get(index..), Some([b'?', tens, ones, ..]) if tens.is_ascii_digit() && ones.is_ascii_digit())
        })
        .collect();
    let ends = starts.iter().skip(1).copied().chain(std::iter::once(bytes.len()));
    starts
        .iter()
        .zip(ends)
        .filter_map(|(&start, end)| {
            let subfield = text.get(start..end)?;
            Some((subfield.get(1..3)?.parse().ok()?, subfield.get(3..)?))
        })
        .collect()
}

/// A text value, trimmed; `None` if empty.
fn text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// `?30`: a German bank code, or the BIC of a SEPA payment. What is neither
/// is reported and kept as the bank code, so that it is not lost.
fn bank(value: &str, party: &mut Party, line: u32, recorder: &mut Recorder) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if is_number(value) {
        party.bank_code = Some(value.to_owned());
        return;
    }
    match Bic::parse(value) {
        Ok(bic) => party.bic = Some(bic),
        Err(_) => {
            recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":86:?30");
            party.bank_code = Some(value.to_owned());
        }
    }
}

/// `?31`: a German account number, or the IBAN of a SEPA payment. One that
/// is not valid is reported and kept as the account number.
fn account(value: &str, party: &mut Party, line: u32, recorder: &mut Recorder) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if value.bytes().take(2).all(|byte| byte.is_ascii_alphabetic()) {
        match Iban::parse(value) {
            Ok(iban) => {
                party.iban = Some(iban);
                return;
            }
            Err(_) => recorder.report(DiagnosticKind::InvalidAccount, Some(line), ":86:?31"),
        }
    }
    party.account_number = Some(value.to_owned());
}

/// `?34`: the text key extension, three digits ([DK 8.2.4]).
fn text_key(value: &str, line: u32, recorder: &mut Recorder) -> Option<u16> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let code = (value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_digit())).then(|| value.parse().ok());
    if code.flatten().is_none() {
        recorder.report(DiagnosticKind::UnknownCode, Some(line), ":86:?34");
    }
    code.flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Limits;

    fn parse_lines(lines: &[&str]) -> (Field86, Vec<DiagnosticKind>) {
        let field = Field { tag: ":86:", line: 1, lines: lines.to_vec(), len: 0 };
        let mut recorder = Recorder::new(&Limits::default());
        let parsed = parse(&field, &mut recorder);
        (parsed, recorder.finish(()).diagnostics.iter().map(|diagnostic| diagnostic.kind).collect())
    }

    fn structured(lines: &[&str]) -> Structured {
        match parse_lines(lines).0 {
            Field86::Structured(structured) => *structured,
            Field86::Unstructured(lines) => panic!("unstructured: {lines:?}"),
        }
    }

    #[test]
    fn subfields_are_split_at_a_question_mark_and_two_digits() {
        assert_eq!(subfields("?00A?20B?C?2"), [(0, "A"), (20, "B?C?2")]);
        assert_eq!(subfields("text?31x"), [(31, "x")]);
        assert!(subfields("").is_empty());
    }

    #[test]
    fn a_subfield_continues_on_the_next_line() {
        let parsed = structured(&["166?00GUTSCHRIFT?31DE171234567800", "00000001?32Erika", " Mustermann"]);
        assert_eq!(parsed.gvc, Some(166));
        assert_eq!(parsed.counterparty.iban.as_ref().map(Iban::as_str), Some("DE17123456780000000001"));
        assert_eq!(parsed.counterparty.name.as_deref(), Some("Erika Mustermann"));
    }

    #[test]
    fn remittance_subfields_are_taken_in_the_order_of_their_numbers() {
        let parsed = structured(&["166?60ende?20SVWZ+Anfang ?29und "]);
        assert_eq!(parsed.remittance.first(keywords::Keyword::Svwz), Some("Anfang und ende"));
    }

    #[test]
    fn a_field_without_the_code_and_subfields_is_narrative() {
        let (parsed, diagnostics) = parse_lines(&["Dauerauftrag", " ", "166 Miete"]);
        assert_eq!(parsed, Field86::Unstructured(vec!["Dauerauftrag".to_owned(), "166 Miete".to_owned()]));
        assert!(diagnostics.is_empty());
        assert_eq!(structured(&["166"]).gvc, Some(166));
    }

    #[test]
    fn unknown_subfields_and_invalid_values_are_reported() {
        let (parsed, diagnostics) = parse_lines(&["166?99x?30NOBIC?31DE00123456780000000001?34ab"]);
        let Field86::Structured(parsed) = parsed else { panic!("unstructured") };
        // Nothing is lost: the texts stand where a number would.
        let party = &parsed.counterparty;
        assert_eq!((party.iban.as_ref(), party.bic.as_ref()), (None, None));
        assert_eq!(party.account_number.as_deref(), Some("DE00123456780000000001"));
        assert_eq!(party.bank_code.as_deref(), Some("NOBIC"));
        let others: Vec<_> = parsed.others.iter().map(|field| (field.name(), field.value())).collect();
        assert_eq!(others, [("?99", "x"), ("?34", "ab")]);
        assert_eq!(parsed.text_key_extension, None);
        assert_eq!(
            diagnostics,
            [
                DiagnosticKind::UnknownField,
                DiagnosticKind::InvalidAccount,
                DiagnosticKind::InvalidAccount,
                DiagnosticKind::UnknownCode
            ]
        );
    }

    const OLD: &str = "105?3012030000?310000202051";

    #[test]
    fn the_iban_keyword_stands_beside_an_old_account_number() {
        let parsed = structured(&[&format!("{OLD}?20IBAN+DE02120300000000202051?21BIC+BYLADEM1001")]);
        let party = &parsed.counterparty;
        assert_eq!(party.iban.as_ref().map(Iban::as_str), Some("DE02120300000000202051"));
        assert_eq!(party.bic.as_ref().map(Bic::as_str), Some("BYLADEM1001"));
        assert_eq!(
            (party.account_number.as_deref(), party.bank_code.as_deref()),
            (Some("0000202051"), Some("12030000"))
        );
        assert!(parsed.others.is_empty());
    }

    #[test]
    fn a_keyword_that_contradicts_a_subfield_is_kept_aside() {
        let (parsed, diagnostics) =
            parse_lines(&["166?31DE17123456780000000001?20IBAN+DE02120300000000202051?21BIC+NOBIC"]);
        let Field86::Structured(parsed) = parsed else { panic!("unstructured") };
        assert_eq!(parsed.counterparty.iban.as_ref().map(Iban::as_str), Some("DE17123456780000000001"));
        let others: Vec<_> = parsed.others.iter().map(|field| (field.name(), field.value())).collect();
        assert_eq!(others, [("IBAN+", "DE02120300000000202051"), ("BIC+", "NOBIC")]);
        assert_eq!(diagnostics, [DiagnosticKind::InvalidAccount]);
    }

    #[test]
    fn an_invalid_iban_keyword_and_the_text_behind_it_are_kept() {
        let parsed = structured(&["166?20IBAN+DE03120300000000202051?21Miete"]);
        assert_eq!(parsed.counterparty, Party::default());
        assert_eq!(parsed.others[0].value(), "DE03120300000000202051Miete");
    }

    #[test]
    fn the_fields_without_a_place_are_bounded() {
        let (parsed, diagnostics) = parse_lines(&[&format!("166{}", "?20EREF+A?21EREF+B".repeat(200))]);
        let Field86::Structured(parsed) = parsed else { panic!("unstructured") };
        assert_eq!(parsed.others.len(), MAX_OTHERS);
        assert_eq!(diagnostics, [DiagnosticKind::UnknownField]);
    }
}
