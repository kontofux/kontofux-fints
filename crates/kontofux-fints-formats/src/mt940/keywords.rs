//! The SEPA keywords in the remittance subfields of `:86:` ([DK 8.2.4],
//! subfields 20 to 29 and 60 to 63): `EREF+`, `KREF+`, `MREF+`, `CRED+`,
//! `DEBT+`, `COAM+`, `OAMT+`, `SVWZ+`, `ABWA+`, `ABWE+`; and `PURP+`,
//! `IBAN+` and `BIC+`, which banks add. Any other identifier of that shape
//! (three or four capital letters and `+`, such as `BREF+` or `ANAM+` of
//! bank dialects) at the start of a subfield ends the value before it.
//!
//! A value goes on over the following subfields until the next keyword: the
//! field does not say where it ends, and banks break it where they like.
//! Only a value whose form says so ends by itself, and text may follow it:
//! an IBAN (the length its country gives it, and its check digits), a BIC
//! and a purpose code.

use crate::types::{Bic, Iban};

/// A keyword the reader knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Keyword {
    /// End-to-end reference.
    Eref,
    /// Reference of the submitting customer (the payment information).
    Kref,
    /// Mandate reference.
    Mref,
    /// Creditor identifier.
    Cred,
    /// Originator's identification code.
    Debt,
    /// Compensation amount of a return.
    Coam,
    /// Original amount of a returned direct debit.
    Oamt,
    /// SEPA remittance information.
    Svwz,
    /// Reference party of the initiator ("abweichender Auftraggeber").
    Abwa,
    /// Reference party of the receiver ("abweichender Empfänger").
    Abwe,
    /// Purpose code.
    Purp,
    /// IBAN of the counterparty.
    Iban,
    /// BIC of the counterparty's bank.
    Bic,
}

impl Keyword {
    const ALL: [(Self, &'static str); 13] = [
        (Self::Eref, "EREF+"),
        (Self::Kref, "KREF+"),
        (Self::Mref, "MREF+"),
        (Self::Cred, "CRED+"),
        (Self::Debt, "DEBT+"),
        (Self::Coam, "COAM+"),
        (Self::Oamt, "OAMT+"),
        (Self::Svwz, "SVWZ+"),
        (Self::Abwa, "ABWA+"),
        (Self::Abwe, "ABWE+"),
        (Self::Purp, "PURP+"),
        (Self::Iban, "IBAN+"),
        (Self::Bic, "BIC+"),
    ];

    /// The keyword as it is written, with its `+`.
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(keyword, _)| *keyword == self).map_or("", |(_, name)| *name)
    }

    /// Whether the form of the keyword's values says where they end.
    fn has_fixed_form(self) -> bool {
        matches!(self, Self::Iban | Self::Bic | Self::Purp)
    }

    /// The length of the value at the start of `text`, where the form of the
    /// keyword's values says where it ends and text may follow. A BIC and a
    /// purpose code end as a word: at a blank, at the end of their subfield
    /// (`ends_subfield`) or before another keyword of this kind. The check
    /// digits of an IBAN leave no doubt without that.
    fn length_of_value(self, text: &str, ends_subfield: impl Fn(usize) -> bool) -> Option<usize> {
        let word = |length: usize| {
            let (word, rest) = text.split_at_checked(length)?;
            let ends = rest.is_empty()
                || rest.starts_with(' ')
                || ends_subfield(length)
                || Self::split(rest).is_some_and(|(next, _)| next.has_fixed_form());
            ends.then_some(word)
        };
        match self {
            Self::Iban => {
                let length = Iban::registered_length(&text.get(..2)?.to_ascii_uppercase())?;
                // The electronic form, and the print form with a blank after
                // every four characters.
                let print_form = length.saturating_add(length.saturating_sub(1) / 4);
                [length, print_form]
                    .into_iter()
                    .find(|&end| text.get(..end).is_some_and(|iban| Iban::parse(iban).is_ok()))
            }
            // A BIC that goes on in the next subfield is the whole text.
            Self::Bic if Bic::parse(text).is_ok() => Some(text.len()),
            Self::Bic => [8, 11].into_iter().find(|&length| word(length).is_some_and(|bic| Bic::parse(bic).is_ok())),
            Self::Purp => word(4).filter(|code| code.bytes().all(|byte| byte.is_ascii_uppercase())).map(str::len),
            _ => None,
        }
    }

    /// The keyword `text` starts with, and the rest.
    fn split(text: &str) -> Option<(Self, &str)> {
        Self::ALL.iter().find_map(|(keyword, prefix)| Some((*keyword, text.strip_prefix(prefix)?)))
    }
}

/// The remittance subfields as values: text without a keyword, and the
/// value of each keyword, in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Segments {
    /// `(None, text)` for text without a keyword, `(Some(keyword), value)`
    /// for a keyword. Values are trimmed and never empty.
    pub items: Vec<(Option<Keyword>, String)>,
}

impl Segments {
    /// The further values of keywords that were there before: of each
    /// keyword but `SVWZ+` the first value is the one that counts. The same
    /// value again says nothing new.
    pub fn repeated(&self) -> Vec<(Keyword, &str)> {
        let mut first: Vec<(Keyword, &str)> = Vec::with_capacity(Keyword::ALL.len());
        let mut repeated = Vec::new();
        for (keyword, value) in &self.items {
            let Some(keyword) = keyword.filter(|keyword| *keyword != Keyword::Svwz) else { continue };
            match first.iter().find(|(seen, _)| *seen == keyword) {
                Some((_, used)) if used == value => {}
                Some(_) => repeated.push((keyword, value.as_str())),
                None => first.push((keyword, value)),
            }
        }
        repeated
    }

    /// Whether the first value of `keyword` stands before every remittance
    /// information (`SVWZ+`).
    pub fn is_before_text(&self, keyword: Keyword) -> bool {
        let mut keywords = self.items.iter().filter_map(|(keyword, _)| *keyword);
        keywords.find(|found| matches!(found, Keyword::Svwz) || *found == keyword) == Some(keyword)
    }

    /// The first value of `keyword`.
    pub fn first(&self, keyword: Keyword) -> Option<&str> {
        self.items.iter().find(|(found, _)| *found == Some(keyword)).map(|(_, value)| value.as_str())
    }
}

/// The identifier `text` starts with, if it has the shape of one: three or
/// four capital letters and `+`.
fn identifier(text: &str) -> Option<&str> {
    let end = text.find('+')?;
    let letters = text.get(..end)?;
    ((3..=4).contains(&letters.len()) && letters.bytes().all(|byte| byte.is_ascii_uppercase())).then(|| &text[..=end])
}

/// Splits the remittance subfields (their values, in the order of their
/// numbers) into segments, calling `unknown` with every identifier the
/// reader does not know.
///
/// "Every identifier must be placed at the start of a subfield. If the
/// length is exceeded, the information is continued in the following
/// subfield without repeating the identifier" ([DK 8.2.4]): a keyword
/// starts a segment, and the following subfields without a keyword continue
/// it, joined as they are. Whether the length was exceeded cannot be told:
/// banks fill their subfields to different widths and break at words, and a
/// reference cut short is worse than text glued to it. An unknown
/// identifier starts a segment of its own, kept as text with the
/// identifier, so that it is not glued onto the value before it. Without
/// any known keyword, each subfield is a segment of its own.
pub(super) fn segments(subfields: &[&str], mut unknown: impl FnMut(&str)) -> Segments {
    let keyed = subfields.iter().any(|value| Keyword::split(value).is_some());
    // Each segment with its text, one part a subfield.
    let mut raw: Vec<(Option<Keyword>, Vec<&str>)> = Vec::new();
    for value in subfields {
        if let Some((keyword, rest)) = Keyword::split(value) {
            raw.push((Some(keyword), vec![rest]));
            continue;
        }
        let other = keyed.then(|| identifier(value)).flatten();
        if let Some(other) = other {
            unknown(other);
        }
        match raw.last_mut() {
            Some((_, parts)) if keyed && other.is_none() => parts.push(value),
            _ => raw.push((None, vec![value])),
        }
    }
    let mut segments = Segments::default();
    for (keyword, parts) in raw {
        match keyword.filter(|keyword| keyword.has_fixed_form()) {
            Some(keyword) => segments.add_fixed(keyword, &parts),
            None => segments.add(keyword, &parts.concat()),
        }
    }
    segments
}

impl Segments {
    /// Adds the value of `keyword`, or text without one, unless it is empty.
    fn add(&mut self, keyword: Option<Keyword>, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.items.push((keyword, text.to_owned()));
        }
    }

    /// Adds the value of `keyword`, whose form says where it ends, and what
    /// follows it in `parts` (one a subfield): the value of another such
    /// keyword, or text. A value of another form stays whole.
    ///
    /// Every turn looks at a bounded part of the text only, so that a field
    /// of many values is read in time linear in its length.
    fn add_fixed(&mut self, keyword: Keyword, parts: &[&str]) {
        let text = parts.concat();
        let subfield_ends: Vec<usize> = parts
            .iter()
            .scan(0_usize, |end, part| {
                *end = end.saturating_add(part.len());
                Some(*end)
            })
            .collect();
        let (mut keyword, mut rest) = (keyword, text.trim());
        loop {
            let start = text.trim_end().len().saturating_sub(rest.len());
            let ends_subfield = |length| subfield_ends.binary_search(&start.saturating_add(length)).is_ok();
            let value = keyword.length_of_value(rest, ends_subfield).and_then(|length| rest.split_at_checked(length));
            let Some((value, behind)) = value else { return self.add(Some(keyword), rest) };
            self.add(Some(keyword), value);
            let behind = behind.trim_start();
            match Keyword::split(behind).filter(|(next, _)| next.has_fixed_form()) {
                Some((next, value)) => (keyword, rest) = (next, value.trim_start()),
                None => return self.add(None, behind),
            }
        }
    }
}

/// Whether the counterparty initiated the payment an entry books, so that
/// `ABWA+` (and not `ABWE+`) names its ultimate party (see the module
/// documentation of [`crate::mt940`], "Ultimate parties").
///
/// `credit` is the direction of the entry; a reversal or a return books
/// the opposite of the original payment.
pub(super) fn counterparty_initiated(credit: bool, reversal: bool, gvc: Option<u16>, direct_debit: bool) -> bool {
    // R-transactions: "the statements always refer to the original
    // transaction" ([DK 8.2.4] footnote 53).
    let is_return = crate::model::TransactionCode { gvc, ..Default::default() }.is_return();
    let original_credit = credit != (reversal || is_return);
    // A credit transfer is initiated by the payer, a direct debit by the
    // payee.
    original_credit != direct_debit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(subfields: &[&str]) -> Vec<(Option<Keyword>, String)> {
        segments(subfields, |_| {}).items
    }

    #[test]
    fn an_unknown_identifier_ends_the_value_before_it_and_is_named() {
        let mut unknown = Vec::new();
        let segments = segments(
            &["SVWZ+Miete Dezember", "BREF+4711", "0815", "IBAN+DE02120300000000202051", "BIC+BYLADEM1001"],
            |id| unknown.push(id.to_owned()),
        );
        assert_eq!(segments.first(Keyword::Svwz), Some("Miete Dezember"));
        assert_eq!(segments.first(Keyword::Iban), Some("DE02120300000000202051"));
        assert_eq!(segments.first(Keyword::Bic), Some("BYLADEM1001"));
        assert!(segments.items.contains(&(None, "BREF+47110815".to_owned())));
        assert_eq!(unknown, ["BREF+"]);
    }

    #[test]
    fn only_capital_letters_before_a_plus_make_an_identifier() {
        assert_eq!((identifier("ANAM+x"), identifier("ABC+")), (Some("ANAM+"), Some("ABC+")));
        for text in ["Gmbh+Co", "AG+CO", "ABCDE+x", "12AB+", "SVWZ", ""] {
            assert_eq!(identifier(text), None, "{text}");
        }
    }

    #[test]
    fn a_keyword_continues_over_subfields_without_anything_added() {
        let items = items(&["EREF+RE-42", "SVWZ+Rechnung 2026-0042 vom", " 10.11.2026", "ABWA+Muster Holding"]);
        assert_eq!(
            items,
            [
                (Some(Keyword::Eref), "RE-42".to_owned()),
                (Some(Keyword::Svwz), "Rechnung 2026-0042 vom 10.11.2026".to_owned()),
                (Some(Keyword::Abwa), "Muster Holding".to_owned()),
            ]
        );
    }

    /// What the reader made of the fields in `keyword_values.txt` before it
    /// knew where an IBAN, a BIC and a purpose code end.
    #[test]
    fn every_value_without_a_fixed_form_reads_as_it_always_did() {
        let recorded = include_str!("../../tests/vectors/mt940/keyword_values.txt");
        let mut cases = 0;
        for line in recorded.lines().filter(|line| !line.starts_with('#')) {
            let mut parts = line.split('\t');
            let subfields: Vec<&str> = parts.next().unwrap().split('|').collect();
            let fixed = |item: &(Option<Keyword>, String)| item.0.is_some_and(Keyword::has_fixed_form);
            let before: Vec<(Option<Keyword>, String)> = parts
                .map(|part| match part.strip_prefix('=') {
                    Some(text) => (None, text.to_owned()),
                    None => Keyword::split(part).map(|(keyword, value)| (Some(keyword), value.to_owned())).unwrap(),
                })
                .filter(|item| !fixed(item))
                .collect();
            let mut now = items(&subfields);
            now.retain(|item| !fixed(item));
            // What is new in between is text that was part of an IBAN, a BIC
            // or a purpose code.
            let mut remaining = now.iter();
            for item in &before {
                let found = remaining.find(|now| *now == item || now.0.is_some());
                assert_eq!(found, Some(item), "{line}\nnow {now:?}");
            }
            assert!(remaining.all(|(keyword, _)| keyword.is_none()), "{line}\nnow {now:?}");
            let has_fixed =
                subfields.iter().any(|value| Keyword::split(value).is_some_and(|(k, _)| k.has_fixed_form()));
            assert!(has_fixed || now == before, "{line}\nnow {now:?}");
            cases += 1;
        }
        assert_eq!(cases, 432);
    }

    #[test]
    fn a_value_goes_on_whatever_the_width_of_its_subfields() {
        // 24 characters, a wrap at a word, and a full subfield.
        for (subfields, value) in [
            (["EREF+2026110412345678901", "2345678901234"], "20261104123456789012345678901234"),
            (["ABWA+Muster Verwaltungs", "gesellschaft mbH"], "Muster Verwaltungsgesellschaft mbH"),
            (["ABWA+Gemeinnuetzige Stiftun", "g Musterstadt"], "Gemeinnuetzige Stiftung Musterstadt"),
            (["MREF+", "M-1"], "M-1"),
        ] {
            assert_eq!(
                items(&subfields),
                [(Keyword::split(subfields[0]).map(|(keyword, _)| keyword), value.to_owned())]
            );
        }
    }

    #[test]
    fn text_behind_a_value_of_fixed_form_is_no_part_of_it() {
        for (keyword, value) in [
            (Keyword::Iban, "DE02120300000000202051"),
            (Keyword::Iban, "DE02 1203 0000 0000 2020 51"),
            (Keyword::Iban, "de02120300000000202051"),
            (Keyword::Iban, "NL91ABNA0417164300"),
            (Keyword::Iban, "FR1420041010050500013M02606"),
            (Keyword::Bic, "BYLADEM1001"),
            (Keyword::Bic, "COBADEFF"),
            (Keyword::Purp, "SALA"),
        ] {
            let expected = [(Some(keyword), value.to_owned()), (None, "Miete Dezember".to_owned())];
            let keyed = format!("{}{value}", keyword.name());
            assert_eq!(items(&[&keyed, "Miete ", "Dezember"]), expected, "{keyed}");
            assert_eq!(items(&[&format!("{keyed} Miete Dezember")]), expected, "{keyed}");
            // The value in two subfields.
            let (first, second) = keyed.split_at(keyed.len() - 2);
            assert_eq!(items(&[first, second, "Miete Dezember"]), expected, "{keyed}");
        }
        let iban = items(&["IBAN+DE02120300000000202051Miete"]);
        assert_eq!(iban[1], (None, "Miete".to_owned()));
    }

    #[test]
    fn what_is_not_of_the_fixed_form_stays_whole() {
        for (keyed, rest) in [
            ("IBAN+DE03120300000000202051", "Miete"),
            ("IBAN+ZZ02120300000000202051", "Miete"),
            ("IBAN+0000202051", "Miete"),
            ("IBAN+D\u{c4}02", "Miete"),
            ("BIC+BYLADEM10", "Lohn"),
            ("BIC+12030000", "Lohn"),
            ("PURP+Sala", "Lohn"),
            ("PURP+SALARY", "Lohn"),
        ] {
            let (keyword, value) = Keyword::split(keyed).unwrap();
            assert_eq!(items(&[keyed, rest]), [(Some(keyword), format!("{value}{rest}"))], "{keyed}");
        }
        // Nothing says where these end.
        assert_eq!(items(&["PURP+SALALohn"]), [(Some(Keyword::Purp), "SALALohn".to_owned())]);
        assert_eq!(items(&["BIC+BYLADEM1001Lohn"]), [(Some(Keyword::Bic), "BYLADEM1001Lohn".to_owned())]);
        // A BIC that goes on in the next subfield.
        assert_eq!(items(&["BIC+BYLADEM1", "001"]), [(Some(Keyword::Bic), "BYLADEM1001".to_owned())]);
    }

    #[test]
    fn only_keywords_of_fixed_form_count_behind_such_a_value() {
        assert_eq!(
            items(&["IBAN+DE02120300000000202051BIC+BYLADEM1001PURP+SALA Lohn"]),
            [
                (Some(Keyword::Iban), "DE02120300000000202051".to_owned()),
                (Some(Keyword::Bic), "BYLADEM1001".to_owned()),
                (Some(Keyword::Purp), "SALA".to_owned()),
                (None, "Lohn".to_owned()),
            ]
        );
        let reference = items(&["IBAN+DE02120300000000202051 EREF+RE-42"]);
        assert_eq!(reference[1], (None, "EREF+RE-42".to_owned()));
    }

    #[test]
    fn a_second_value_of_a_keyword_is_told_apart() {
        let segments = segments(&["EREF+A", "EREF+B", "EREF+A", "SVWZ+x", "SVWZ+y"], |_| {});
        assert_eq!(segments.repeated(), [(Keyword::Eref, "B")]);
    }

    #[test]
    fn a_keyword_behind_the_remittance_information_is_told_apart() {
        let before = |subfields: &[&str]| segments(subfields, |_| {}).is_before_text(Keyword::Oamt);
        assert!(before(&["EREF+A", "OAMT+20,50", "SVWZ+x", "OAMT+9,"]));
        assert!(!before(&["SVWZ+x", "OAMT+20,50"]));
        assert!(!before(&["EREF+A"]));
    }

    #[test]
    fn without_keywords_each_subfield_is_a_segment() {
        let items = items(&["Einzahlung Filiale", "Hauptstrasse 1", " "]);
        assert_eq!(items, [(None, "Einzahlung Filiale".to_owned()), (None, "Hauptstrasse 1".to_owned())]);
    }

    #[test]
    fn text_before_the_first_keyword_is_one_segment() {
        let items = items(&["Vorab", " Text", "SVWZ+Rest"]);
        assert_eq!(items, [(None, "Vorab Text".to_owned()), (Some(Keyword::Svwz), "Rest".to_owned())]);
    }

    #[test]
    fn a_keyword_counts_only_at_the_start_of_a_subfield() {
        let items = items(&["SVWZ+Betrag", " EREF+ist Text"]);
        assert_eq!(items, [(Some(Keyword::Svwz), "Betrag EREF+ist Text".to_owned())]);
        assert_eq!(segments(&["EREF+", "SVWZ+x"], |_| {}).first(Keyword::Eref), None);
    }

    #[test]
    fn the_counterparty_initiated_received_transfers_and_charged_direct_debits() {
        // Credit transfers: received (credit) by the counterparty's order;
        // sent (debit) by the owner's.
        assert!(counterparty_initiated(true, false, Some(166), false));
        assert!(!counterparty_initiated(false, false, Some(116), false));
        // Direct debits: charged (debit) by the counterparty, collected
        // (credit) by the owner.
        assert!(counterparty_initiated(false, false, Some(105), true));
        assert!(!counterparty_initiated(true, false, Some(171), true));
    }

    #[test]
    fn reversals_and_returns_refer_to_the_original_payment() {
        // A returned transfer the owner sent comes back as a credit.
        assert!(!counterparty_initiated(true, false, Some(159), false));
        assert!(!counterparty_initiated(true, true, Some(166), false));
        // The recredit of a direct debit charged to the owner (RD, 181).
        assert!(counterparty_initiated(true, true, Some(181), true));
        // The return of a direct debit the owner collected (109, a debit).
        assert!(!counterparty_initiated(false, false, Some(109), true));
    }
}
