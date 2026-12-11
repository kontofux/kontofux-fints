//! The SEPA keywords in the remittance subfields of `:86:` ([DK 8.2.4],
//! subfields 20 to 29 and 60 to 63): `EREF+`, `KREF+`, `MREF+`, `CRED+`,
//! `DEBT+`, `COAM+`, `OAMT+`, `SVWZ+`, `ABWA+`, `ABWE+`; and `PURP+`,
//! `IBAN+` and `BIC+`, which banks add. Any other identifier of that shape
//! (three or four capital letters and `+`, such as `BREF+` or `ANAM+` of
//! bank dialects) at the start of a subfield ends the value before it.
//!
//! Banks also put text without a keyword behind a value. It is told from
//! the value's continuation by the rules of the field: a value continues in
//! the next subfield only where it fills its own, an IBAN has the length
//! its country gives it, and a BIC and a purpose code end at a blank.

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

/// The length of a remittance subfield ([DK 8.2.4] "..27").
const SUBFIELD_LEN: usize = 27;

/// One segment while the subfields are read.
#[derive(Debug)]
struct Open {
    keyword: Option<Keyword>,
    text: String,
    /// Whether the next subfield without a keyword continues the segment.
    continues: bool,
}

impl Open {
    /// The segment that the subfield `subfield` starts.
    fn new(keyword: Option<Keyword>, text: &str, subfield: &str) -> Self {
        let mut open = Self { keyword, text: text.to_owned(), continues: true };
        open.read_to(subfield);
        open
    }

    /// Takes note that the text goes on to the end of `subfield`. A value
    /// is continued where its length is exceeded, so that it fills the
    /// subfield, or all but a blank at its end that was lost; also where
    /// nothing of it was there yet. Free text always goes on.
    fn read_to(&mut self, subfield: &str) {
        let full = subfield.chars().count().saturating_add(1) >= SUBFIELD_LEN;
        self.continues = full || self.text.trim().is_empty() || matches!(self.keyword, None | Some(Keyword::Svwz));
    }
}

/// Splits the remittance subfields (their values, in the order of their
/// numbers) into segments, calling `unknown` with every identifier the
/// reader does not know.
///
/// "Every identifier must be placed at the start of a subfield. If the
/// length is exceeded, the information is continued in the following
/// subfield without repeating the identifier" ([DK 8.2.4]): a keyword
/// starts a segment, and the following subfields without a keyword continue
/// it, joined as they are, as long as each is full. A subfield without a
/// keyword after one that is not is text of its own. An unknown identifier
/// starts a segment of its own, kept as text with the identifier, so that
/// it is not glued onto the value before it. Without any known keyword,
/// each subfield is a segment of its own.
pub(super) fn segments(subfields: &[&str], mut unknown: impl FnMut(&str)) -> Segments {
    let keyed = subfields.iter().any(|value| Keyword::split(value).is_some());
    let mut raw: Vec<Open> = Vec::new();
    for value in subfields {
        if let Some((keyword, rest)) = Keyword::split(value) {
            raw.push(Open::new(Some(keyword), rest, value));
            continue;
        }
        let other = keyed.then(|| identifier(value)).flatten();
        if let Some(other) = other {
            unknown(other);
        }
        match raw.last_mut() {
            Some(open) if keyed && other.is_none() && open.continues => {
                open.text.push_str(value);
                open.read_to(value);
            }
            _ => raw.push(Open::new(None, value, value)),
        }
    }
    let mut segments = Segments::default();
    for Open { keyword, text, .. } in raw {
        segments.add(keyword, &text);
    }
    segments
}

impl Segments {
    /// Adds the value of `keyword`, or text without one. What follows an
    /// IBAN, a BIC or a purpose code in the same text is added on its own.
    fn add(&mut self, mut keyword: Option<Keyword>, text: &str) {
        let mut text = text.trim();
        while !text.is_empty() {
            let (value, rest) = match keyword {
                Some(Keyword::Iban) => split_iban(text),
                Some(Keyword::Bic) => split_token(text, |token| Bic::parse(token).is_ok()),
                Some(Keyword::Purp) => split_token(text, |token| token.len() <= 4),
                _ => (text.to_owned(), ""),
            };
            self.items.push((keyword, value));
            (keyword, text) = match Keyword::split(rest) {
                Some((keyword, rest)) => (Some(keyword), rest.trim()),
                None => (None, rest),
            };
        }
    }
}

/// Splits the text of `IBAN+` where the IBAN ends by the length its country
/// gives it, in the electronic or the print form, and returns it in the
/// electronic form. Nothing is split off where the country is not known or
/// the text is shorter or no IBAN at all.
fn split_iban(text: &str) -> (String, &str) {
    let whole = (text.to_owned(), "");
    let Some(length) = text.get(..2).and_then(Iban::registered_length) else { return whole };
    let mut iban = String::with_capacity(length);
    for (index, character) in text.char_indices() {
        if iban.len() == length {
            return (iban, text.get(index..).unwrap_or_default().trim());
        }
        match character {
            // The print form has a blank after every four characters.
            ' ' if iban.len() % 4 == 0 => {}
            character if character.is_ascii_alphanumeric() => iban.push(character),
            _ => return whole,
        }
    }
    if iban.len() == length { (iban, "") } else { whole }
}

/// Splits `text` at its first blank if what is before it is `valid`.
fn split_token(text: &str, valid: impl Fn(&str) -> bool) -> (String, &str) {
    match text.split_once(' ') {
        Some((token, rest)) if valid(token) => (token.to_owned(), rest.trim()),
        _ => (text.to_owned(), ""),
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

    #[test]
    fn plain_text_behind_a_short_value_is_no_part_of_it() {
        // [DK 8.2.4]: only a value whose length is exceeded is continued.
        for (keyword, value) in [
            (Keyword::Eref, "RE-42"),
            (Keyword::Kref, "PMTINF-1"),
            (Keyword::Mref, "M-0815"),
            (Keyword::Cred, "DE98ZZZ09999999999"),
            (Keyword::Debt, "ID-1"),
            (Keyword::Abwa, "Muster Holding"),
            (Keyword::Abwe, "Erika Tochter"),
            (Keyword::Bic, "BYLADEM1001"),
            (Keyword::Purp, "SALA"),
            (Keyword::Oamt, "20,50"),
            (Keyword::Coam, "3,00"),
        ] {
            let keyed = format!("{}{value}", keyword.name());
            let expected = [(Some(keyword), value.to_owned()), (None, "Miete Dezember".to_owned())];
            assert_eq!(items(&[&keyed, "Miete ", "Dezember"]), expected, "{keyed}");
        }
    }

    #[test]
    fn a_value_that_fills_its_subfield_is_continued() {
        let first = "ABWA+Gemeinnuetzige Stiftun";
        assert_eq!(first.len(), SUBFIELD_LEN);
        assert_eq!(
            items(&[first, "g Musterstadt", "Spende"]),
            [(Some(Keyword::Abwa), "Gemeinnuetzige Stiftung Musterstadt".to_owned()), (None, "Spende".to_owned())]
        );
        // The blank at the end of a full subfield may be lost on the way;
        // a value may also start in the next subfield.
        assert_eq!(items(&["EREF+RE-2026-0042-ABCDEFGH", "X"])[0].1, "RE-2026-0042-ABCDEFGHX");
        assert_eq!(items(&["MREF+", "M-1"]), [(Some(Keyword::Mref), "M-1".to_owned())]);
    }

    #[test]
    fn an_iban_ends_where_its_country_says() {
        let (iban, text) = ("DE02120300000000202051", "Miete Dezember");
        let expected = [(Some(Keyword::Iban), iban.to_owned()), (None, text.to_owned())];
        // A German IBAN fills the subfield exactly.
        assert_eq!(items(&["IBAN+DE02120300000000202051", text]), expected);
        assert_eq!(items(&["IBAN+DE02120300000000202051 Miete Dezember"]), expected);
        assert_eq!(items(&["IBAN+DE02 1203 0000 0000 20", "20 51 Miete Dezember"]), expected);
        // A shorter and a longer country.
        assert_eq!(items(&["IBAN+NL91ABNA0417164300", "Miete"])[0].1, "NL91ABNA0417164300");
        let french = items(&["IBAN+FR1420041010050500013M0", "2606Miete"]);
        assert_eq!(french[0].1, "FR1420041010050500013M02606");
        assert_eq!(french[1], (None, "Miete".to_owned()));
        // Another keyword right behind it.
        assert_eq!(items(&["IBAN+DE02120300000000202051BIC+BYLADEM1001"])[1].0, Some(Keyword::Bic));
    }

    #[test]
    fn what_is_no_iban_is_not_split() {
        for text in ["DE0212030000", "ZZ02120300000000202051 Miete", "DE02-1203", "1234567", "DE"] {
            assert_eq!(split_iban(text), (text.to_owned(), ""), "{text}");
        }
    }

    #[test]
    fn a_second_value_of_a_keyword_is_told_apart() {
        let segments = segments(&["EREF+A", "EREF+B", "EREF+A", "SVWZ+x", "SVWZ+y"], |_| {});
        assert_eq!(segments.repeated(), [(Keyword::Eref, "B")]);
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
