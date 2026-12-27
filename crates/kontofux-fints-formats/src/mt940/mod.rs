//! SWIFT MT940 (customer statement) and MT942 (interim transaction
//! report), as German banks deliver them.
//!
//! # What is read
//!
//! The rules are those of the DFÜ agreement, appendix 3 ("Specification of
//! Data Formats", version 3.8, chapter 8, which describes MT940 and MT942 as
//! German banks deliver them until November 2025; later versions drop the
//! chapter), referred to by FinTS for HKKAZ and HKKAN ([Messages C.2.1.1]).
//!
//! A document is a sequence of messages, each ended by `-` on a line of its
//! own (CR LF `-`, 8.1 rule 5). Each becomes one [`Statement`]; a statement
//! the bank splits over pages (`:28C:` with a sheet number, interim balances
//! `:60M:` and `:62M:`) becomes one per page. A file in a SWIFT envelope
//! (`{1:…}{2:…}{4:` … `-}`), as exports have it, is read the same.
//!
//! | Field | Content | Goes to |
//! |---|---|---|
//! | `:20:` | transaction reference | [`Statement::id`] |
//! | `:25:` (or `:25P:`) | bank code `/` account, BIC `/` account, or IBAN | [`Statement::account`] |
//! | `:28C:` | statement and sheet number | [`Statement::sequence`], as written |
//! | `:60F:`, `:60M:` | opening balance (date `000000` for the first statement) | [`BalanceKind::Opening`], `InterimOpening` |
//! | `:61:` | value date, entry date, `C`, `D`, `RC` (a debit) or `RD` (a credit), funds code, amount, `N` and transaction type, customer and bank reference, `/OCMT/`, `/CHGS/` | one [`Entry`] with one [`TransactionDetails`] |
//! | `:86:` | details of the preceding `:61:` (fields the reader does not know may stand between them; a second `:86:` continues the first) | the same entry |
//! | `:62F:`, `:62M:` | closing balance; its date is the booking day of an entry without entry date ([`Entry::booking_date_or_statement`]) | [`BalanceKind::Closing`], `InterimClosing` |
//! | `:64:`, `:65:` | available and forward available balance | [`BalanceKind::Available`], `ForwardAvailable` |
//! | `:86:` after `:62a:` | information on the statement as a whole | [`Statement::additional_information`] |
//! | `:13D:` | MT942: creation date and time, offset from UTC | [`Statement::created_at`] |
//! | `:90D:`, `:90C:` | MT942: count and sum of debits and credits | [`Statement::summary`], checked against the entries |
//! | `:34F:` | MT942: floor limit | the currency, otherwise not kept |
//!
//! Within `:61:` the entry gets the dates, the signed amount, the reversal
//! indicator and the bank reference ([`Entry::bank_reference`]); its
//! details get the transaction type ([`TransactionCode::swift`], `NTRF`),
//! the customer reference ([`References::customer`], absent for `NONREF`
//! and for `KREF+`, which says that the reference is the `KREF+` of
//! `:86:`),
//! `/OCMT/` and `/CHGS/` ([`TransactionDetails::original_amount`],
//! [`TransactionDetails::charges`]), and what else subfield 9 says
//! ([`TransactionDetails::additional_information`]). Six-digit dates `YYMMDD` lie between
//! 1980 and 2079 (8.1 rule 10).
//!
//! Field `:86:` is unstructured in the SWIFT standard. German banks
//! structure it (8.2.4): a three-digit business transaction code
//! ([`TransactionCode::gvc`] of the details), then subfields introduced by
//! `?` and two digits, in any order and across lines:
//!
//! | Subfield | Content | Goes to |
//! |---|---|---|
//! | `?00` | booking text | the entry's [`TransactionCode::booking_text`] |
//! | `?10` | prima nota | [`TransactionCode::prima_nota`] |
//! | `?20` to `?29`, `?60` to `?63` | remittance, with SEPA keywords | below |
//! | `?30` | bank code or BIC of the counterparty | [`Party::bank_code`], [`Party::bic`] |
//! | `?31` | account number or IBAN of the counterparty | [`Party::account_number`], [`Party::iban`] |
//! | `?32`, `?33` | name of the counterparty, joined | [`Party::name`] |
//! | `?34` | text key extension, the SEPA return reason as a number | [`TransactionCode::text_key_extension`] |
//! | any other | | [`TransactionDetails::other_fields`] |
//!
//! Within the remittance subfields a keyword starts a subfield:
//!
//! | Keyword | Goes to |
//! |---|---|
//! | `EREF+` | [`References::end_to_end_id`], absent for `NOTPROVIDED`; of a cheque also [`References::cheque_number`] |
//! | `KREF+`, `MREF+`, `CRED+`, `DEBT+` | [`References::payment_information_id`], [`References::mandate_id`], [`References::creditor_id`], [`References::originator_id`] |
//! | `SVWZ+` | one piece of [`Remittance::unstructured`] |
//! | `PURP+` | [`Remittance::purpose_code`] |
//! | `IBAN+`, `BIC+` | the counterparty's [`Party::iban`] and [`Party::bic`] where `?31` and `?30` give none, also beside an old account number or bank code there |
//! | `OAMT+`, `COAM+` | of a return, before its `SVWZ+`: [`TransactionDetails::original_amount`] and [`TransactionDetails::charges`] where `:61:` gives none, the amount of the returned direct debit, and the charges with the interest compensation |
//! | `ABWA+`, `ABWE+` | the ultimate parties, below |
//!
//! Its value continues in the following subfields until the next keyword,
//! joined as they are, without anything in between: "if the length is
//! exceeded, the information is continued in the following subfield"
//! (8.2.4). Text a bank puts behind a value without a keyword is therefore
//! read as a part of it, since nothing in the field tells the two apart.
//! Only three values end by themselves, and what follows them is a piece of
//! the remittance of its own: a valid IBAN (by the length its country gives
//! it and its check digits), and a BIC of 8 or 11 characters and a purpose
//! code of four capital letters at a blank or the end of a subfield.
//!
//! Another identifier of that shape (three or four capital letters and `+`,
//! such as `BREF+`) ends the value before it and is kept as a piece of the
//! remittance of its own, reported as [`DiagnosticKind::UnknownField`].
//! Text before the first keyword is one piece of the remittance.
//! Remittance subfields without any keyword are one piece each. A `:86:`
//! without that structure is kept as unstructured remittance, one piece per
//! line. `/OCMT/` and `/CHGS/` in the remittance information, where banks may
//! put them too (8.2.4, footnote 51), are text only and no amounts: nothing
//! tells them from a purpose the payer wrote like that.
//!
//! A value that cannot be read or that contradicts the one used (an
//! `IBAN+` beside another IBAN in `?31`, an `OAMT+` beside another
//! `/OCMT/` or in what is no return, a keyword a second time) is kept as the
//! bank sent it ([`TransactionDetails::other_fields`]). Beyond a hundred in
//! one entry the rest is left out and reported.
//!
//! # Ultimate parties: `ABWA+` and `ABWE+`
//!
//! The two keywords name the reference party ("abweichender Auftraggeber",
//! "abweichender Empfänger") of one side of the payment, and which side
//! depends on the payment (8.2.4): `ABWA+` is the ultimate debtor of a
//! credit transfer and the ultimate creditor of a direct debit, that is the
//! ultimate party of whoever *initiated* the payment; `ABWE+` is the
//! ultimate creditor of a credit transfer and the ultimate debtor of a
//! direct debit, the ultimate party of whoever *received* the order. The
//! counterparty's one is its [`Party::ultimate_name`]; the account owner's
//! own is that of [`TransactionDetails::own_party`].
//!
//! The counterparty initiated the payment if it is a credit transfer the
//! account owner received or a direct debit drawn from the account owner;
//! it received the order if the account owner sent the transfer or
//! collected the direct debit. The reader decides with what the entry
//! says:
//!
//! - a direct debit is a transaction with a mandate reference (`MREF+`) or
//!   a creditor identifier (`CRED+`), everything else a credit transfer;
//! - the direction is the sign of the entry, reversed for a reversal (`RC`,
//!   `RD`) and for a return (an R-transaction, business transaction codes
//!   108 to 111, 159, 160, 181, 183 and 184 of 8.2.7.1), because "in the
//!   case of R-transactions, these statements always refer to the original
//!   transaction" (8.2.4, footnote 53).
//!
//! So the counterparty of an outgoing transfer has `ABWE+` (the payee's
//! ultimate creditor), that of an incoming one `ABWA+` (the payer's
//! ultimate debtor), that of a direct debit charged to the account `ABWA+`
//! (the creditor's reference party), and that of the return of a direct
//! debit the account owner collected `ABWE+` (the debtor's reference
//! party).
//!
//! # Tolerance
//!
//! Tolerated and reported as [`Diagnostic`](crate::Diagnostic)s, with
//! everything else read as usual: line ends other than CR LF (LF alone, and
//! the `@@` of older FinTS servers) as [`DiagnosticKind::Structure`]; a
//! missing `-` after the last message, also `Structure`; a missing line end
//! between the `-` of one document and the next (`-:20:`), `Structure`; a line inside a
//! field that starts with a hyphen (wrapped text such as `-11-18`, or a
//! lone `-` that no message start follows), which continues its field
//! rather than end the message, `Structure`; an amount of `:61:` without
//! its decimal comma (`25` for `25,`) and a `/` between currency and amount
//! of `/OCMT/` or `/CHGS/` (`/CHGS/EUR/1,50/`, Deutsche Bank), `Structure`;
//! unknown fields and unknown subfields of `:86:`, as
//! [`DiagnosticKind::UnknownField`]; a date that is not a day, as
//! [`DiagnosticKind::InvalidDate`]: absent, or, where only the day lies
//! beyond the end of its month (30 February: German banks count interest
//! in months of 30 days), the last day of the month; an IBAN in `?31` with
//! wrong check digits, as [`DiagnosticKind::InvalidAccount`] (the IBAN is
//! absent, its text is the [`Party::account_number`]), and likewise a `?30`
//! that is neither a BIC nor a bank code ([`Party::bank_code`]); text outside the character set of the format (8.1: the SWIFT
//! set and the upper half of ISO 8859-1, without braces), as
//! [`DiagnosticKind::Charset`]. Values that must agree and do not are
//! reported as [`DiagnosticKind::Inconsistent`] and kept as sent: MT942
//! sums in `:90D:` or `:90C:` against the entries, the opening balance plus
//! the entries against the closing balance.
//!
//! An entry whose `:61:` cannot be read (an amount that is not a number,
//! parts not where the field has them) is not guessed: it is missing from
//! [`Statement::entries`], and the statement records it
//! ([`Statement::unreadable`], [`Statement::is_complete`]), reported as
//! [`DiagnosticKind::Unreadable`]. Its `:86:` goes with it; the text of both
//! is [`Unreadable::content`](crate::Unreadable::content).
//!
//! Not tolerated ([`ReadError::Malformed`], naming the field): a message
//! without `:20:` or `:25:`, a balance that cannot be read (mark, currency
//! or amount), and a message with entries but without any currency (no
//! `:60a:`, `:62a:`, `:34F:` or `:90a:`), whose amounts would have none.
//! A document whose first field is not a field of an MT message is
//! [`ReadError::NotRecognised`]; an empty one has no statements.
//!
//! The reader is a pure function of its input: it works on the bytes in one
//! pass, in time linear in their length, and does not panic on any input.
//!
//! # Character set
//!
//! SWIFT restricts MT messages to its "x" character set; the DFÜ agreement
//! extends it by the upper half of ISO 8859-1, so umlauts are allowed. Banks
//! send ISO 8859-1 within FinTS and often UTF-8 in file exports. The reader
//! takes bytes, accepts UTF-8 if the document is valid UTF-8 and reads it as
//! ISO 8859-1 otherwise ([`Encoding::guess`] says which it takes);
//! [`read_with_encoding`] overrides the guess. Bytes
//! that are not valid in an encoding the caller insisted on are replaced by
//! U+FFFD and reported as [`DiagnosticKind::Charset`].

mod entry;
mod field61;
mod field86;
mod keywords;
mod message;
mod sums;
mod values;

pub use crate::swift::Encoding;

use crate::diag::{Limits, Read, ReadError};
use crate::model::Statement;
use crate::swift;
use crate::swift::lexer::MessageStart;
#[cfg(doc)]
use crate::{
    diag::DiagnosticKind,
    model::{BalanceKind, Entry, Party, References, Remittance, TransactionCode, TransactionDetails},
};

/// Reads an MT940 or MT942 document: every message in it, as one
/// [`Statement`] each. The entries of an MT942 are
/// [`EntryStatus::Pending`](crate::model::EntryStatus::Pending).
///
/// `document` is untrusted input, bounded by `limits`.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read(document: &[u8], limits: &Limits) -> Result<Read<Vec<Statement>>, ReadError> {
    read_with_encoding(document, Encoding::Guess, limits)
}

/// Like [`read`], for a document whose encoding is known.
///
/// # Errors
///
/// [`ReadError`] if the document as a whole cannot be read: not this format, an unsupported schema,
/// broken beyond what the reader tolerates, or beyond `limits`. What is read despite deviations
/// comes with its diagnostics instead.
pub fn read_with_encoding(
    document: &[u8],
    encoding: Encoding,
    limits: &Limits,
) -> Result<Read<Vec<Statement>>, ReadError> {
    let mut entries = swift::EntryCount::new(limits);
    swift::read(document, encoding, limits, START, |message, recorder| {
        message::statement(&message, &mut entries, recorder)
    })
}

/// A message starts with `:20:` ([DK 8.2.1]): where the end marker of the
/// one before is missing, the next `:20:` ends it.
/// After it comes `:21:` or the account.
const START: MessageStart = MessageStart { starts: |tag, _| tag == ":20:", second: &[":21:", ":25:", ":25P:"] };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::LimitKind;

    #[test]
    fn an_empty_document_has_no_statements() {
        let limits = Limits::default();
        for empty in [&b""[..], b"\r\n", b"\r\n-\r\n"] {
            let read = read(empty, &limits).unwrap();
            assert!(read.value.is_empty() && read.is_clean());
        }
    }

    #[test]
    fn a_document_that_does_not_start_with_a_field_is_not_recognised() {
        let limits = Limits::default();
        for other in [&b"%PDF-1.7"[..], b"<?xml version='1.0'?><Document/>", b"Buchungstag;Betrag\r\n:20:X"] {
            assert_eq!(read(other, &limits), Err(ReadError::NotRecognised));
        }
    }

    #[test]
    fn the_input_is_bounded_before_it_is_decoded() {
        let tiny = Limits { max_len: 4, ..Limits::default() };
        assert_eq!(read(b":20:STARTUMS", &tiny), Err(ReadError::TooLarge(LimitKind::Len)));
        assert_eq!(Encoding::default(), Encoding::Guess);
    }

    #[test]
    fn arbitrary_bytes_never_panic() {
        // A cheap stand-in for the fuzzer: every prefix of a document with
        // every field, and the same with bytes flipped.
        let document = b"\r\n:20:X\r\n:25:12345678/1\r\n:28C:1/1\r\n:60F:C261117EUR1,00\r\n\
:61:2611181118RDR1,00NTRFKREF+//B\r\n/OCMT/EUR1,/CHGS/X\r\n:86:166?00A?20EREF+X?21ABWE+Y?3\r\n1DE00?32N?34x\r\n\
:62M:D261118EUR0,\r\n:34F:EURD1,\r\n:90D:1EUR1,00\r\n:86:I\r\n-";
        let limits = Limits::default();
        for end in 0..=document.len() {
            let _ = read(&document[..end], &limits);
            let mut flipped = document.to_vec();
            if let Some(byte) = flipped.get_mut(end) {
                *byte ^= 0xA5;
            }
            let _ = read(&flipped, &limits);
        }
    }
}
