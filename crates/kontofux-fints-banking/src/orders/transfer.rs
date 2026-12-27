//! A SEPA credit transfer in plain fields, and how a batch of them is
//! submitted.

use std::fmt;

use kontofux_fints::op::RecipientAccount;
use kontofux_fints::types::{Amount, Bic, Iban, OrderRef};

use crate::error::{Field, FieldError, FieldProblem};

/// The most characters of each part of a recipient's name ("Name 1
/// Empfänger", "Name 2 Empfänger" [Messages D]).
const NAME_PART: usize = 35;

/// A SEPA credit transfer in plain fields.
///
/// Nothing is checked when the value is built; `prepare_*` checks
/// everything before anything is sent and shows what will be sent
/// ([`PreparedOrder`](crate::PreparedOrder)).
///
/// # Characters
///
/// Payment documents allow the DK character set: the basic SEPA set plus
/// `ä ö ü Ä Ö Ü ß & * $ %` (DFÜ agreement appendix 3, 2.1). The fields are
/// treated differently, on purpose (ARCHITECTURE.md §21 item 22):
///
/// - **Names stay as written.** `Müller & Söhne GmbH` is sent as it is: the
///   payee's bank compares it with the account holder's name (Verification
///   of Payee), and a transliterated name matches worse. A character
///   outside the DK set is an error naming the field
///   ([`Field::PayeeName`](crate::Field::PayeeName)); nothing is replaced.
/// - **The purpose is converted to the basic SEPA set** by default, as
///   German banking apps do, because some receiving banks show only that
///   set: `ü` becomes `ue`, `ß` becomes `ss`, accented letters lose their
///   accent, `&` becomes `+` (the table of
///   [`charset::convert`](kontofux_fints_formats::charset::convert)). A character
///   without a sensible replacement is an error naming it. The conversion
///   is part of the prepared order
///   ([`PreparedOrder::conversions`](crate::PreparedOrder::conversions)),
///   shown before anything is submitted. [`Transfer::keep_purpose`] sends
///   the purpose as written instead (DK set, else an error).
#[derive(Clone, PartialEq, Eq)]
pub struct Transfer {
    pub(crate) payee_name: String,
    pub(crate) payee_iban: Iban,
    pub(crate) payee_bic: Option<Bic>,
    pub(crate) amount: Amount,
    pub(crate) purpose: String,
    pub(crate) convert_purpose: bool,
    pub(crate) end_to_end_id: Option<String>,
    pub(crate) ordering_name: Option<String>,
    pub(crate) reference: Option<OrderRef>,
}

impl Transfer {
    /// A transfer of `amount` (in euro) to the account `iban` of `name`.
    /// The name is sent as written.
    pub fn new(name: impl Into<String>, iban: Iban, amount: Amount) -> Self {
        Self {
            payee_name: name.into(),
            payee_iban: iban,
            payee_bic: None,
            amount,
            purpose: String::new(),
            convert_purpose: true,
            end_to_end_id: None,
            ordering_name: None,
            reference: None,
        }
    }

    /// A transfer of `amount` (in euro) to an account the bank lists as
    /// recipient ([`recipient_accounts`](crate::blocking::Bank::recipient_accounts)),
    /// with its name, IBAN and BIC, for
    /// [`prepare_internal_transfer`](crate::blocking::Bank::prepare_internal_transfer).
    ///
    /// The bank names the holder of an account it keeps itself, but may
    /// leave out the name of another one: the transfer then needs one from
    /// the application ([`Transfer::new`] with the account's IBAN).
    ///
    /// # Errors
    ///
    /// [`FieldError`] for [`Field::PayeeIban`] where the bank lists the
    /// account without an IBAN, which a SEPA document cannot name.
    pub fn to_recipient(recipient: &RecipientAccount, amount: Amount) -> Result<Self, FieldError> {
        let iban = recipient.account().iban().cloned();
        let iban = iban.ok_or_else(|| FieldError::new(Field::PayeeIban, FieldProblem::Missing))?;
        let (first, second) = (recipient.name().unwrap_or_default(), recipient.second_name().unwrap_or_default());
        // A first part that fills its 35 characters is cut anywhere; the
        // second one goes on where it ends.
        let separator = if second.is_empty() || first.chars().count() >= NAME_PART { "" } else { " " };
        let transfer = Self::new(format!("{first}{separator}{second}"), iban, amount);
        Ok(match recipient.account().bic() {
            Some(bic) => transfer.bic(bic.clone()),
            None => transfer,
        })
    }

    /// What the payee is told ("Verwendungszweck"), at most 140 characters
    /// as sent.
    #[must_use]
    pub fn purpose(mut self, purpose: impl Into<String>) -> Self {
        self.purpose = purpose.into();
        self
    }

    /// Sends the purpose as written instead of converting it to the basic
    /// SEPA character set: umlauts, `ß` and `&` stay, anything else outside
    /// the DK set is refused.
    #[must_use]
    pub fn keep_purpose(mut self) -> Self {
        self.convert_purpose = false;
        self
    }

    /// The BIC of the payee's bank, where the payer's bank asks for it.
    #[must_use]
    pub fn bic(mut self, bic: Bic) -> Self {
        self.payee_bic = Some(bic);
        self
    }

    /// An identification that travels with the payment to the payee and
    /// comes back in the payer's statement, at most 35 characters.
    #[must_use]
    pub fn end_to_end_id(mut self, id: impl Into<String>) -> Self {
        self.end_to_end_id = Some(id.into());
        self
    }

    /// The name of the ordering party, instead of the account holder's name
    /// the bank keeps for the account ("Name des Kontoinhabers" of the user
    /// parameter data). Checked like the payee's name.
    #[must_use]
    pub fn ordering_name(mut self, name: impl Into<String>) -> Self {
        self.ordering_name = Some(name.into());
        self
    }

    /// Gives the transfer the application's own reference (its database
    /// key; new for every transfer). It is never sent to the bank; it is how
    /// the application recognises the transfer among the accepted orders,
    /// the orders in doubt and a pending challenge after a restart.
    #[must_use]
    pub fn reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The amount.
    pub fn amount(&self) -> Amount {
        self.amount
    }
}

impl fmt::Debug for Transfer {
    /// Payee and purpose are the user's payment data: not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transfer").field("amount", &self.amount.to_string()).finish_non_exhaustive()
    }
}

/// How a transfer is executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Speed {
    /// A SEPA credit transfer (`HKCCS`), executed on the next business day.
    #[default]
    Standard,
    /// A SEPA instant credit transfer (`HKIPZ`): on the payee's account
    /// within seconds. FinTS has no scheduled instant payment
    /// [Messages C.10.2.9.1].
    Instant,
}

/// How a batch of transfers is submitted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BatchOptions {
    pub(crate) speed: Speed,
    pub(crate) single_bookings: bool,
    pub(crate) without_payee_verification: bool,
    pub(crate) ordering_name: Option<String>,
    pub(crate) reference: Option<OrderRef>,
}

impl BatchOptions {
    /// A batch booked as one sum, at standard speed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Instant transfers (`HKIPM`).
    #[must_use]
    pub fn instant(mut self) -> Self {
        self.speed = Speed::Instant;
        self
    }

    /// Asks the bank to book each transfer on its own line instead of one
    /// sum, where the bank allows the choice.
    #[must_use]
    pub fn single_bookings(mut self) -> Self {
        self.single_bookings = true;
        self
    }

    /// Waives the Verification of Payee of the batch (`HKVOO`): the bank's
    /// notice about authorising without a check comes with the challenge
    /// and must be shown [VOP C.10.7.2].
    #[must_use]
    pub fn without_payee_verification(mut self) -> Self {
        self.without_payee_verification = true;
        self
    }

    /// The ordering party's name for the batch, instead of the account
    /// holder's ([`Transfer::ordering_name`] is for single transfers; in a
    /// batch it is refused).
    #[must_use]
    pub fn ordering_name(mut self, name: impl Into<String>) -> Self {
        self.ordering_name = Some(name.into());
        self
    }

    /// The application's own reference for the batch, never sent.
    #[must_use]
    pub fn reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }
}
