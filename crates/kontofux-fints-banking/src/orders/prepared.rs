//! A prepared order (docs/API.md §3.5): everything checked,
//! the document written, what will be sent shown, nothing sent.

use std::fmt;

use kontofux_fints::setup::AccessId;
use kontofux_fints::state::{AccessState, StateError};
use kontofux_fints_formats::charset::{Conversion, Replacement};

use super::bytes;
use super::recipe::{Recipe, Writing};
use super::summary::OrderSummary;
use crate::error::{Error, Field};
use crate::plan::{Facade, Request, Start};

/// A text of the order that will be sent other than written: converted to
/// the basic SEPA character set.
#[derive(Clone, PartialEq, Eq)]
pub struct FieldConversion {
    field: Field,
    transaction: Option<usize>,
    conversion: Conversion,
}

impl FieldConversion {
    pub(crate) fn new(field: Field, transaction: Option<usize>, conversion: Conversion) -> Self {
        Self { field, transaction, conversion }
    }

    /// The field.
    pub fn field(&self) -> Field {
        self.field
    }

    /// In a batch: the position of the transaction, from zero.
    pub fn transaction(&self) -> Option<usize> {
        self.transaction
    }

    /// The text as written.
    pub fn original(&self) -> &str {
        self.conversion.original()
    }

    /// The text as it will be sent.
    pub fn sent(&self) -> &str {
        self.conversion.converted()
    }

    /// Every replacement: position, character as written, what it became.
    pub fn replacements(&self) -> &[Replacement] {
        self.conversion.replacements()
    }
}

impl fmt::Debug for FieldConversion {
    /// The field and the number of replacements: the texts are user data.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldConversion")
            .field("field", &self.field)
            .field("transaction", &self.transaction)
            .field("replacements", &self.replacements().len())
            .finish()
    }
}

/// The state of the access an order was prepared under: the access and
/// the versions of its parameter data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Binding {
    pub(crate) access: AccessId,
    pub(crate) bank: Option<u16>,
    pub(crate) user: Option<u16>,
}

impl Binding {
    pub(crate) fn of(access: &AccessId, state: &AccessState) -> Self {
        let bank = state.bank().map(kontofux_fints::state::BankParameters::version);
        let user = state.user().map(kontofux_fints::state::UserParameters::version);
        Self { access: access.clone(), bank, user }
    }
}

/// An order with every local check done and its document written, ready to
/// be submitted with [`submit`](crate::blocking::Bank::submit). Nothing was
/// sent.
///
/// Show [`PreparedOrder::summary`] and every
/// [`PreparedOrder::conversions`] to the user before submitting: that is
/// exactly what will be sent. The order cannot be changed any more; prepare
/// a new one instead. It is bound to the access and the parameter data it
/// was prepared under: after new parameter data `submit` refuses it
/// ([`Error::Stale`]).
///
/// # Keeping it, or handing it to another process
///
/// [`PreparedOrder::to_bytes`] is the order in a versioned form that
/// [`PreparedOrder::from_bytes`] reads back, in this process or another
/// one, without the access: to show it in one process and submit it from
/// another, or to keep it until the user confirms. What is kept is what the
/// order is written from (the application's fields, the account, the
/// holder's name, the schema, the document's id), never the document
/// itself: reading it writes the document again, so the summary, the
/// conversions and the document of the order read back are those of the
/// order that was shown, byte for byte, and cannot disagree with each
/// other whatever the bytes say. The bytes hold no PIN, TAN or key; they
/// hold the user's payment data (names, IBANs, amounts, purposes): protect
/// them like the application's other banking data.
pub struct PreparedOrder<O> {
    pub(crate) order: O,
    pub(crate) summary: OrderSummary,
    pub(crate) conversions: Vec<FieldConversion>,
    pub(crate) recipe: Recipe,
}

impl<O> PreparedOrder<O> {
    /// What the order does.
    pub fn summary(&self) -> &OrderSummary {
        &self.summary
    }

    /// Every text that will be sent other than written, one per field and
    /// transaction; empty if everything is sent as written.
    pub fn conversions(&self) -> &[FieldConversion] {
        &self.conversions
    }

    /// The protocol library's operation, with the written document
    /// ([`order`](PreparedOrder::order)`.document()`). A change of a held
    /// order names it by its id
    /// ([`PendingTransfer::from_order_id`](kontofux_fints::op::PendingTransfer::from_order_id),
    /// [`StandingOrder::from_order_id`](kontofux_fints::op::StandingOrder::from_order_id)).
    pub fn order(&self) -> &O {
        &self.order
    }

    /// The order in its persistent form, for [`PreparedOrder::from_bytes`]
    /// (see [Keeping it](PreparedOrder#keeping-it-or-handing-it-to-another-process)).
    ///
    /// # Examples
    ///
    /// ```
    /// # use kontofux_fints_testkit::{bank::{MockBank, Scenario}, env::FixedClock, fixtures};
    /// # use kontofux_fints_banking::blocking::Bank;
    /// use kontofux_fints_banking::{Amount, Iban, PreparedOrder, Speed, Transfer, ops::CreditTransfer};
    /// # let mock = MockBank::new(Scenario::new());
    /// # let mut bank = Bank::builder(mock.setup(), mock.clone()).clock(FixedClock::default()).build();
    /// # let credentials = fixtures::credentials();
    /// # bank.synchronize(&credentials)?;
    /// # bank.select_tan_method(fixtures::tan_method())?;
    /// # bank.login(&credentials)?;
    /// # let account = bank.known_accounts()[0].clone();
    /// let transfer = Transfer::new("Jürgen Müller", Iban::parse("DE02120300000000202051")?, Amount::eur("12.50")?);
    /// let order = bank.prepare_transfer(&account, &transfer, Speed::Standard)?;
    /// let kept = order.to_bytes();
    /// // Later, or in another process:
    /// let order = PreparedOrder::<CreditTransfer>::from_bytes(&kept)?;
    /// assert_eq!(order.summary().payments()[0].name(), "Jürgen Müller");
    /// bank.submit(&credentials, order)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn to_bytes(&self) -> Vec<u8> {
        bytes::encode(&self.recipe)
    }
}

impl<O: Request> PreparedOrder<O> {
    /// Reads an order [`PreparedOrder::to_bytes`] wrote and writes it again:
    /// the very order that was prepared, with its summary and conversions,
    /// still bound to the access and parameter data it was prepared under.
    /// The bytes are read as untrusted input (bounded, checked, every field
    /// checked again as `prepare_*` checks it); nothing is sent.
    ///
    /// The checks that need the access are not made again here:
    /// [`submit`](crate::blocking::Bank::submit) refuses an order of another
    /// access or of older parameter data ([`Error::Stale`]), and the bank
    /// refuses an execution date that has passed meanwhile.
    ///
    /// # Errors
    ///
    /// [`Error::State`]: bytes that are not a prepared order of this
    /// version ([`StateError::NotRecognised`], [`StateError::TooNew`]), cut
    /// off ([`StateError::Truncated`]), changed or invalid
    /// ([`StateError::Corrupt`]), too large ([`StateError::Limit`]), or of
    /// another kind of order than `O` ([`StateError::WrongKind`]);
    /// [`Error::Field`], [`Error::NotOffered`], [`Error::Document`] for an
    /// order whose fields no longer pass the checks of this version.
    ///
    /// [`StateError::NotRecognised`]: kontofux_fints::state::StateError::NotRecognised
    /// [`StateError::TooNew`]: kontofux_fints::state::StateError::TooNew
    /// [`StateError::Truncated`]: kontofux_fints::state::StateError::Truncated
    /// [`StateError::Corrupt`]: kontofux_fints::state::StateError::Corrupt
    /// [`StateError::Limit`]: kontofux_fints::state::StateError::Limit
    /// [`StateError::WrongKind`]: kontofux_fints::state::StateError::WrongKind
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        Self::from_recipe(bytes::decode(bytes).map_err(Error::State)?)
    }

    /// The prepared order `recipe` writes.
    pub(crate) fn from_recipe(recipe: Recipe) -> Result<Self, Error> {
        let Writing { order, summary, conversions } = recipe.write()?;
        let order = order.into::<O>().ok_or(Error::State(StateError::WrongKind))?;
        Ok(Self { order, summary, conversions, recipe })
    }
}

impl<O> fmt::Debug for PreparedOrder<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedOrder")
            .field("summary", &self.summary)
            .field("conversions", &self.conversions)
            .finish_non_exhaustive()
    }
}

/// `submit`: the call of the order in the open dialog; only the binding and the record's capacity are checked again.
///
/// # Errors
///
/// [`Error::Stale`] for an order prepared under other parameter data or for
/// another access; [`Error::OrdersUnsettled`] when the record is full.
pub(crate) fn submit<O: Request>(
    access: &AccessId,
    state: &AccessState,
    (accepted, in_doubt, limit): (usize, usize, usize),
    order: PreparedOrder<O>,
    facade: &Facade,
    max_pages: u32,
) -> Result<Start<O>, Error> {
    if order.recipe.binding != Binding::of(access, state) {
        return Err(Error::Stale);
    }
    super::checks::capacity(accepted, in_doubt, limit)?;
    O::submission(order, facade, max_pages)
}
