//! The card and the terminal of a card payment (camt `CardTx`, version 08,
//! DFÜ agreement appendix 3, 7.1.7.14).

use std::fmt;

use super::DateTime;

/// The card and the terminal of a card payment.
///
/// The card number is masked when it is read. What authorises payments or
/// nobody needs to read a statement (expiry date, service code, track data,
/// security code, chip data, the account of a prepaid card) is never read.
/// This holds for the elements made for them, also in the text of an entry
/// that cannot be read ([`Unreadable::content`](crate::Unreadable::content));
/// a free text, such as the remittance information, stays as the bank sent
/// it, also if there is a card number in it.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Card {
    pub(crate) number: Option<String>,
    pub(crate) sequence_number: Option<String>,
    pub(crate) brand: Option<String>,
    pub(crate) terminal_id: Option<String>,
    pub(crate) terminal_name: Option<String>,
    pub(crate) paid_at: Option<DateTime>,
    pub(crate) reference: Option<String>,
}

impl Card {
    /// The card number with all but its last four digits replaced by `*`
    /// (`PAN`). A number the bank masked itself stays as the bank sent it.
    pub fn masked_number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    /// Which of several cards with the same number it is (`CardSeqNb`).
    pub fn sequence_number(&self) -> Option<&str> {
        self.sequence_number.as_deref()
    }

    /// The card scheme (`CardBrnd/Id`), for example `GIROCARD`.
    pub fn brand(&self) -> Option<&str> {
        self.brand.as_deref()
    }

    /// The identification of the terminal (`POI/Id/Id`).
    pub fn terminal_id(&self) -> Option<&str> {
        self.terminal_id.as_deref()
    }

    /// The name of the terminal (`POI/Id/ShrtNm`, or else `POI/SysNm`).
    pub fn terminal_name(&self) -> Option<&str> {
        self.terminal_name.as_deref()
    }

    /// When the card was used (`Tx/Indv/TxId/TxDtTm`). German banks give
    /// it as [`TransactionDates::transaction`](super::TransactionDates::transaction)
    /// instead.
    pub fn paid_at(&self) -> Option<DateTime> {
        self.paid_at
    }

    /// The terminal's reference of the payment (`Tx/Indv/TxId/TxRef`).
    pub fn reference(&self) -> Option<&str> {
        self.reference.as_deref()
    }
}

impl fmt::Debug for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Card").field("has_number", &self.number.is_some()).finish_non_exhaustive()
    }
}

/// `number` with at most its last four digits in clear. A number with the
/// bank's own mask, which leaves at most the first six and the last four
/// digits (the most a masked number shows), stays as it is.
#[cfg(feature = "xml")]
pub(crate) fn mask(number: &str) -> String {
    let digits = number.chars().filter(char::is_ascii_digit).count();
    let masked = number.chars().any(|character| matches!(character, '*' | 'X' | 'x' | '#' | '.'));
    if masked && digits <= 10 {
        return number.to_owned();
    }
    let compact: Vec<char> = number.chars().filter(|character| !matches!(character, ' ' | '-')).collect();
    // Of a number too short for a card nothing is shown.
    let shown = if compact.len() >= 8 { 4 } else { 0 };
    let hidden = compact.len().saturating_sub(shown);
    compact.iter().enumerate().map(|(index, digit)| if index < hidden { '*' } else { *digit }).collect()
}

#[cfg(all(test, feature = "xml"))]
mod tests {
    use super::*;

    #[test]
    fn at_most_the_last_four_digits_of_a_card_number_stay() {
        assert_eq!(mask("4111111111111111"), "************1111");
        assert_eq!(mask("4111 1111-1111 1111"), "************1111");
        assert_eq!(mask("1234567"), "*******");
        assert_eq!(mask(""), "");
    }

    #[test]
    fn the_bank_s_own_mask_stays_unless_it_shows_too_much() {
        assert_eq!(mask("411111XXXXXX1111"), "411111XXXXXX1111");
        assert_eq!(mask("************1111"), "************1111");
        assert_eq!(mask("41111111111X1111"), "************1111");
    }
}
