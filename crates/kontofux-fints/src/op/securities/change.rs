//! The change of a securities order: `HKWOA` [Messages C.4.1.3.2].

use super::convert::{self, Common};
use super::{InformationRef, SecuritiesOrderReceipt, SecuritiesOrderRef};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::op::address::kti;
use crate::sealed;
use crate::types::{AccountRef, Amount, Currency, Date, Decimal, OrderRef};
use crate::v3::segment::business::securities::change::{
    ChangeParameters, ClearingAccountChange, HiwoaV4, HiwoasV4, Hkwoa, HkwoaV4,
};
use crate::v3::segment::element::An;
use crate::v3::segment::{EncodeError, Family};

/// A limit as a change states it: a value in a currency, or a percentage
/// ("Wert" or "Prozent", never both [Messages C.4.1.3.2]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    Value(Amount),
    Percent(Decimal),
}

/// The limits of an order, as far as a change sets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Limits {
    price: Option<Limit>,
    stop: Option<Limit>,
    second_price: Option<Limit>,
    trailing_distance: Option<Limit>,
}

/// Changes a securities order (`HKWOA`): only what is set here is sent,
/// "nur diejenigen Felder …, die tatsächlich geändert werden sollen", and
/// only what the bank lists as changeable is accepted [Messages C.4.1.3.2].
/// Everything else needs a cancellation and a new order. Like a
/// cancellation, it holds only as far as the order was not executed in the
/// meantime.
///
/// Every limit given as a value must be in the same currency ("Limitwährung"
/// is one element); a percentage replaces the value of the same limit and
/// the other way round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSecuritiesOrder {
    depot: AccountRef,
    order: SecuritiesOrderRef,
    limit_kind: Option<String>,
    limits: Limits,
    time_limit_kind: Option<String>,
    valid_until: Option<Date>,
    clearing_account: Option<AccountRef>,
    nominal: Option<Decimal>,
    phone: Option<String>,
    information: Vec<InformationRef>,
    reference: Option<OrderRef>,
}

impl ChangeSecuritiesOrder {
    /// A change of `order` in `depot` that changes nothing yet.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use kontofux_fints::blocking::Access;
    /// # use kontofux_fints_testkit::bank::{MockBank, Scenario};
    /// # use kontofux_fints_testkit::fixtures;
    /// # let bank = MockBank::new(Scenario::new());
    /// # let entropy = kontofux_fints_testkit::env::InsecureCountingEntropy::default();
    /// # let mut access = Access::builder(bank.setup(), bank).entropy(entropy).build();
    /// # let credentials = fixtures::credentials();
    /// # let account = fixtures::account();
    /// use kontofux_fints::op::{ChangeSecuritiesOrder, SecuritiesOrderRef};
    /// use kontofux_fints::types::OrderId;
    ///
    /// let order = SecuritiesOrderRef::by_id(OrderId::new("WP-0001")?);
    /// let step = access.execute(&credentials, ChangeSecuritiesOrder::new(account, order))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(depot: impl Into<AccountRef>, order: SecuritiesOrderRef) -> Self {
        Self {
            depot: depot.into(),
            order,
            limit_kind: None,
            limits: Limits::default(),
            time_limit_kind: None,
            valid_until: None,
            clearing_account: None,
            nominal: None,
            phone: None,
            information: Vec::new(),
            reference: None,
        }
    }

    /// The kind of limit ("Art des Limits", a SWIFT code of four
    /// characters: `MAKT`, `LMTO`, `STOP`, `STLI`, `MTLO`, or the bank's).
    #[must_use]
    pub fn limit_kind(mut self, code: &str) -> Self {
        self.limit_kind = Some(code.to_owned());
        self
    }

    /// The price limit as a value.
    #[must_use]
    pub fn price_limit(mut self, limit: Amount) -> Self {
        self.limits.price = Some(Limit::Value(limit));
        self
    }

    /// The price limit as a percentage ("Prozentlimit").
    #[must_use]
    pub fn price_limit_percent(mut self, percent: Decimal) -> Self {
        self.limits.price = Some(Limit::Percent(percent));
        self
    }

    /// The stop limit as a value.
    #[must_use]
    pub fn stop_limit(mut self, limit: Amount) -> Self {
        self.limits.stop = Some(Limit::Value(limit));
        self
    }

    /// The stop limit as a percentage.
    #[must_use]
    pub fn stop_limit_percent(mut self, percent: Decimal) -> Self {
        self.limits.stop = Some(Limit::Percent(percent));
        self
    }

    /// The second price limit as a value.
    #[must_use]
    pub fn second_price_limit(mut self, limit: Amount) -> Self {
        self.limits.second_price = Some(Limit::Value(limit));
        self
    }

    /// The second price limit as a percentage.
    #[must_use]
    pub fn second_price_limit_percent(mut self, percent: Decimal) -> Self {
        self.limits.second_price = Some(Limit::Percent(percent));
        self
    }

    /// The trailing distance as a value.
    #[must_use]
    pub fn trailing_distance(mut self, distance: Amount) -> Self {
        self.limits.trailing_distance = Some(Limit::Value(distance));
        self
    }

    /// The trailing distance as a percentage.
    #[must_use]
    pub fn trailing_distance_percent(mut self, percent: Decimal) -> Self {
        self.limits.trailing_distance = Some(Limit::Percent(percent));
        self
    }

    /// The kind of time limit ("Art des Zeitlimits", a SWIFT code).
    #[must_use]
    pub fn time_limit_kind(mut self, code: &str) -> Self {
        self.time_limit_kind = Some(code.to_owned());
        self
    }

    /// The last day the order is valid ("Zeitlimit").
    #[must_use]
    pub fn valid_until(mut self, date: Date) -> Self {
        self.valid_until = Some(date);
        self
    }

    /// The new cash account.
    #[must_use]
    pub fn clearing_account(mut self, account: impl Into<AccountRef>) -> Self {
        self.clearing_account = Some(account.into());
        self
    }

    /// The new quantity ("Nominale").
    #[must_use]
    pub fn nominal(mut self, quantity: Decimal) -> Self {
        self.nominal = Some(quantity);
        self
    }

    /// A telephone number for the bank's questions; mandatory where the
    /// bank's parameters say so, refused before sending if missing there.
    #[must_use]
    pub fn phone(mut self, number: &str) -> Self {
        self.phone = Some(number.to_owned());
        self
    }

    /// The important information the user has read and confirmed.
    #[must_use]
    pub fn acknowledging(mut self, information: impl IntoIterator<Item = InformationRef>) -> Self {
        self.information = information.into_iter().collect();
        self
    }

    /// The application's own reference of the change ([`OrderRef`]).
    #[must_use]
    pub fn with_reference(mut self, reference: OrderRef) -> Self {
        self.reference = Some(reference);
        self
    }

    /// The depot.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The order to change.
    pub fn order(&self) -> &SecuritiesOrderRef {
        &self.order
    }
}

impl sealed::Sealed for ChangeSecuritiesOrder {}

impl Operation for ChangeSecuritiesOrder {
    type Output = SecuritiesOrderReceipt;
    const KIND: OperationKind = OperationKind::ChangeSecuritiesOrder;

    fn reference(&self) -> Option<&OrderRef> {
        self.reference.as_ref()
    }

    /// `HKWOA` 4, submitted as an order, with what the change sets and
    /// nothing else. Refused before sending if the bank does not offer the
    /// transaction, the UPD do not permit it for the depot, the change
    /// touches what `HIWOAS` does not list as changeable
    /// ([`NotOffered::NotAllowed`](crate::error::NotOffered::NotAllowed)),
    /// the limit values are in different currencies, or the telephone
    /// number is missing where it is mandatory ([`Error::Invalid`]).
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkwoa>()?;
        cx.permitted(&self.depot, Hkwoa::ID)?;
        let parameters = cx.parameters::<HiwoasV4>().map(|hiwoas| hiwoas.parameters);
        self.check_changeable(parameters.as_ref())?;
        if parameters.as_ref().is_some_and(|p| p.phone_mandatory) && self.phone.is_none() {
            return Err(Error::Invalid(EncodeError::Missing { field: "phone" }));
        }
        let (order_id, order_number) = convert::identifiers(&self.order)?;
        let limits = self.limits;
        let (price_limit, percent_limit) = split(limits.price);
        let (stop_limit, stop_limit_percent) = split(limits.stop);
        let (second_price_limit, second_price_limit_percent) = split(limits.second_price);
        let (trailing_distance, trailing_distance_percent) = split(limits.trailing_distance);
        let segment = HkwoaV4 {
            depot: convert::depot_element(&self.depot, cx)?,
            order_id,
            order_number,
            limit_kind: code(self.limit_kind.as_deref(), "limit_kind")?,
            limit_currency: self.limits.currency()?,
            price_limit,
            stop_limit,
            second_price_limit,
            trailing_distance,
            percent_limit,
            stop_limit_percent,
            second_price_limit_percent,
            trailing_distance_percent,
            time_limit_kind: code(self.time_limit_kind.as_deref(), "time_limit_kind")?,
            time_limit: self.valid_until,
            clearing_account: self.clearing_account.as_ref().map(|account| kti(account, cx)).transpose()?,
            nominal: self.nominal,
            phone: self.phone.as_deref().map(An::new).transpose().map_err(|_| invalid("phone"))?,
            information: convert::references(&self.information)?,
        };
        Ok(Plan::new(Hkwoa::ID).segment(segment))
    }

    /// The receipt of `HIWOA`, with the previous identifiers where the bank
    /// replaced them.
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<SecuritiesOrderReceipt, Error> {
        let mut answers = answer.responses::<HiwoaV4>()?.into_iter();
        let Some(first) = answers.next() else {
            return Ok(Common::empty().receipt(answer));
        };
        let mut important = first.important_information;
        important.extend(answers.flat_map(|hiwoa| hiwoa.important_information));
        let previous_order_id = convert::order_id(first.previous_order_id);
        let previous_order_number = convert::order_number(first.previous_order_number);
        let common = Common {
            resend_required: first.resend_required,
            order_id: first.order_id,
            order_number: first.order_number,
            status: first.status,
            information: first.information.map(|text| text.as_str().to_owned()),
            important_information: important,
        };
        Ok(SecuritiesOrderReceipt { previous_order_id, previous_order_number, ..common.receipt(answer) })
    }
}

impl ChangeSecuritiesOrder {
    /// Refuses a change that touches what `HIWOAS` does not list as
    /// changeable [Messages D "Parameter Wertpapierorderänderung"]. Without
    /// `HIWOAS` nothing is known to be changeable.
    fn check_changeable(&self, parameters: Option<&ChangeParameters>) -> Result<(), Error> {
        let allowed = |rule: fn(&ChangeParameters) -> bool| parameters.is_some_and(rule);
        let changes: [(bool, bool, &'static str); 9] = [
            (self.limit_kind.is_some(), allowed(|p| p.limit_kind_changeable), "changing the kind of limit"),
            (self.limits.price.is_some(), allowed(|p| p.price_limit_changeable), "changing the price limit"),
            (self.limits.stop.is_some(), allowed(|p| p.stop_limit_changeable), "changing the stop limit"),
            (
                self.limits.second_price.is_some(),
                allowed(|p| p.second_price_limit_changeable),
                "changing the second price limit",
            ),
            (
                self.limits.trailing_distance.is_some(),
                allowed(|p| p.trailing_distance_changeable),
                "changing the trailing distance",
            ),
            (
                self.time_limit_kind.is_some(),
                allowed(|p| p.time_limit_kind_changeable),
                "changing the kind of time limit",
            ),
            (self.valid_until.is_some(), allowed(|p| p.time_limit_changeable), "changing the time limit"),
            (
                self.clearing_account.is_some(),
                allowed(|p| p.clearing_account != ClearingAccountChange::No),
                "changing the clearing account",
            ),
            (self.nominal.is_some(), allowed(|p| p.nominal_changeable), "changing the quantity"),
        ];
        match changes.iter().find(|(changed, changeable, _)| *changed && !changeable) {
            Some((_, _, what)) => Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkwoa::ID, what })),
            None => Ok(()),
        }
    }
}

impl Limits {
    /// "Limitwährung": the one currency of the limits given as values;
    /// values in different currencies are refused before sending.
    fn currency(&self) -> Result<Option<Currency>, Error> {
        let values = [self.price, self.stop, self.second_price, self.trailing_distance];
        let mut currencies = values.iter().filter_map(|limit| match limit {
            Some(Limit::Value(amount)) => Some(amount.currency),
            _ => None,
        });
        let first = currencies.next();
        if currencies.any(|currency| Some(currency) != first) {
            return Err(invalid("limit_currency"));
        }
        Ok(first)
    }
}

/// A limit as its value and its percentage element: one of them set.
fn split(limit: Option<Limit>) -> (Option<Decimal>, Option<Decimal>) {
    match limit {
        Some(Limit::Value(amount)) => (Some(amount.value), None),
        Some(Limit::Percent(percent)) => (None, Some(percent)),
        None => (None, None),
    }
}

/// A SWIFT code of four characters ("Art des Limits", "Art des
/// Zeitlimits", `an 4`).
fn code(code: Option<&str>, field: &'static str) -> Result<Option<An<4>>, Error> {
    code.map(An::new).transpose().map_err(|_| invalid(field))
}

fn invalid(field: &'static str) -> Error {
    Error::Invalid(EncodeError::Invalid { field })
}
