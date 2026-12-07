//! The SEPA keywords in the remittance subfields of `:86:` ([DK 8.2.4],
//! subfields 20 to 29 and 60 to 63): `EREF+`, `KREF+`, `MREF+`, `CRED+`,
//! `DEBT+`, `COAM+`, `OAMT+`, `SVWZ+`, `ABWA+`, `ABWE+`; and `PURP+`,
//! `IBAN+` and `BIC+`, which banks add. Any other identifier of that shape
//! (three or four capital letters and `+`, such as `BREF+` or `ANAM+` of
//! bank dialects) at the start of a subfield ends the value before it.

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
/// it, joined as they are. An unknown identifier starts a segment of its
/// own, kept as text with the identifier, so that it is not glued onto the
/// value before it. Without any known keyword, each subfield is a segment
/// of its own.
pub(super) fn segments(subfields: &[&str], mut unknown: impl FnMut(&str)) -> Segments {
    let keyed = subfields.iter().any(|value| Keyword::split(value).is_some());
    let mut raw: Vec<(Option<Keyword>, String)> = Vec::new();
    for value in subfields {
        if let Some((keyword, rest)) = Keyword::split(value) {
            raw.push((Some(keyword), rest.to_owned()));
            continue;
        }
        let other = keyed.then(|| identifier(value)).flatten();
        if let Some(other) = other {
            unknown(other);
        }
        match raw.last_mut() {
            Some((_, text)) if keyed && other.is_none() => text.push_str(value),
            _ => raw.push((None, (*value).to_owned())),
        }
    }
    let items = raw
        .into_iter()
        .filter_map(|(keyword, text)| {
            let text = text.trim();
            (!text.is_empty()).then(|| (keyword, text.to_owned()))
        })
        .collect();
    Segments { items }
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
