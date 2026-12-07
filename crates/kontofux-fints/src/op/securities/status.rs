//! The states of securities orders: `HKWSO` [Messages C.4.2.2.3], paged by
//! touchdown points [Formals B.6.3].

use super::convert;
use super::{SecuritiesOrderRef, SecuritiesOrderStatus};
use crate::dialog::plan::{AnswerCx, Plan, PlanCx};
use crate::dialog::{Operation, OperationKind};
use crate::error::{Error, NotOffered};
use crate::payload::{Payload, PayloadFormat};
use crate::sealed;
use crate::types::{AccountRef, Date, Time, Touchdown};
use crate::v3::segment::business::securities::OrderFilter;
use crate::v3::segment::business::securities::status::{HiwsoV5, HiwsosV5, Hkwso, HkwsoV5, OrderStatusParameters};
use crate::v3::segment::{EncodeError, Family};

/// "Auftragsfilter" holds one to nine states [Messages D].
const MAX_STATES: usize = 9;

/// Asks for the states of the securities orders of a depot (`HKWSO`), or
/// of all depots of the user, narrowed by order, period and state.
///
/// It is also how an application that kept no identifiers learns the
/// [`SecuritiesOrderRef`] a change or a cancellation needs
/// [Messages C.4.2.2.3].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecuritiesOrders {
    depot: AccountRef,
    all_depots: bool,
    order: Option<SecuritiesOrderRef>,
    from: Option<Date>,
    to: Option<Date>,
    states: Vec<SecuritiesOrderStatus>,
    own_orders_only: bool,
    order_copies: bool,
    settlements: bool,
    touchdown: Option<Touchdown>,
}

impl SecuritiesOrders {
    /// The orders of `depot`.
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
    /// use kontofux_fints::op::SecuritiesOrders;
    ///
    /// let step = access.execute(&credentials, SecuritiesOrders::of(account))?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn of(depot: impl Into<AccountRef>) -> Self {
        Self {
            depot: depot.into(),
            all_depots: false,
            order: None,
            from: None,
            to: None,
            states: Vec::new(),
            own_orders_only: false,
            order_copies: false,
            settlements: false,
            touchdown: None,
        }
    }

    /// The orders of every depot of the user; `any_depot` is one of them,
    /// as the request must name one [Messages C.4.2.2.3 "Depot"].
    pub fn of_all_depots(any_depot: impl Into<AccountRef>) -> Self {
        Self { all_depots: true, ..Self::of(any_depot) }
    }

    /// Only this order.
    #[must_use]
    pub fn order(mut self, order: SecuritiesOrderRef) -> Self {
        self.order = Some(order);
        self
    }

    /// Only orders from this date on.
    #[must_use]
    pub fn since(mut self, date: Date) -> Self {
        self.from = Some(date);
        self
    }

    /// Only orders up to and including this date.
    #[must_use]
    pub fn until(mut self, date: Date) -> Self {
        self.to = Some(date);
        self
    }

    /// Only orders in one of these states ("Auftragsfilter", one to nine
    /// states; more are refused before sending).
    #[must_use]
    pub fn in_states(mut self, states: impl IntoIterator<Item = SecuritiesOrderStatus>) -> Self {
        self.states = states.into_iter().collect();
        self
    }

    /// Only orders the user gave ("Nur selbst erteilte Aufträge").
    #[must_use]
    pub fn own_orders_only(mut self) -> Self {
        self.own_orders_only = true;
        self
    }

    /// With a copy of each order ("Orderauskunft gewünscht": the MT 502 and
    /// when the bank accepted or refused it). Only where the bank allows
    /// it; otherwise refused before sending.
    #[must_use]
    pub fn with_order_copies(mut self) -> Self {
        self.order_copies = true;
        self
    }

    /// With the execution notice and settlement of each order, where they
    /// exist ("Weitere Informationen gewünscht").
    #[must_use]
    pub fn with_settlements(mut self) -> Self {
        self.settlements = true;
        self
    }

    /// The depot named.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// Whether every depot is asked about.
    pub fn all_depots(&self) -> bool {
        self.all_depots
    }

    /// The touchdown point this request continues from, if any.
    pub fn touchdown(&self) -> Option<&Touchdown> {
        self.touchdown.as_ref()
    }
}

impl sealed::Sealed for SecuritiesOrders {}

impl Operation for SecuritiesOrders {
    type Output = Vec<SecuritiesOrderState>;
    const KIND: OperationKind = OperationKind::SecuritiesOrders;

    /// `HKWSO` 5 with the depot, the filters asked for and the touchdown
    /// point of the page before; "Orderauskunft gewünscht" `J` or `N` where
    /// the BPD allow it, empty otherwise. Refused before sending if the bank
    /// does not offer the transaction, the UPD do not permit it for the
    /// depot, order copies are asked for where the BPD do not allow them,
    /// more than nine states are asked for or the period ends before it
    /// starts.
    fn plan(&self, cx: &PlanCx<'_>) -> Result<Plan, Error> {
        cx.version::<Hkwso>()?;
        cx.permitted(&self.depot, Hkwso::ID)?;
        crate::op::check_period(self.from, self.to)?;
        let parameters = cx.parameters::<HiwsosV5>().map(|hiwsos| hiwsos.parameters);
        self.check_allowed(parameters.as_ref())?;
        let details_allowed = parameters.as_ref().is_some_and(|p| p.details_allowed);
        let (order_id, order_number) = match &self.order {
            Some(order) => convert::identifiers(order)?,
            None => (None, None),
        };
        let filter = match self.states.len() {
            0 => None,
            1..=MAX_STATES => Some(OrderFilter(self.states.clone())),
            _ => return Err(Error::Invalid(EncodeError::Invalid { field: "filter" })),
        };
        Ok(Plan::new(Hkwso::ID).segment(HkwsoV5 {
            depot: convert::depot_element(&self.depot, cx)?,
            all_depots: self.all_depots,
            details_wanted: details_allowed.then_some(self.order_copies),
            more_information: self.settlements,
            own_orders_only: self.own_orders_only,
            order_id,
            order_number,
            from: self.from,
            to: self.to,
            filter,
            max_entries: None,
            touchdown: self.touchdown.clone(),
        }))
    }

    /// One state per `HIWSO` of the page; none without (return code 9220,
    /// "Es liegen keine Informationen für Order vor", or 3010).
    fn output(answer: &mut AnswerCx<'_, '_>) -> Result<Vec<SecuritiesOrderState>, Error> {
        let listed = answer.responses::<HiwsoV5>()?;
        listed.into_iter().map(|hiwso| SecuritiesOrderState::read(hiwso, answer)).collect()
    }
}

impl SecuritiesOrders {
    /// What `HIWSOS` must allow before the request is sent: order copies
    /// ("Orderauskunft gewünscht erlaubt"), own orders only ("Nur selbst
    /// erteilte Aufträge wählbar") and the states asked for ("Zulässige
    /// Abfragen", no restriction where empty).
    fn check_allowed(&self, parameters: Option<&OrderStatusParameters>) -> Result<(), Error> {
        let not_allowed = |what| Err(Error::NotOffered(NotOffered::NotAllowed { segment: Hkwso::ID, what }));
        if self.order_copies && !parameters.is_some_and(|p| p.details_allowed) {
            return not_allowed("order copies");
        }
        if self.own_orders_only && !parameters.is_some_and(|p| p.own_orders_selectable) {
            return not_allowed("own orders only");
        }
        let allowed = parameters.map(|p| p.allowed_queries.as_slice()).unwrap_or_default();
        let listed = |state: &SecuritiesOrderStatus| {
            let code = SecuritiesOrderStatus::CODES.iter().find(|(listed, _)| listed == state);
            let number = code.and_then(|(_, code)| code.parse::<u64>().ok());
            number.is_some_and(|number| allowed.iter().any(|query| query.get() == number))
        };
        if !allowed.is_empty() && !self.states.iter().all(listed) {
            return not_allowed("a state the bank does not list");
        }
        Ok(())
    }
}

paged_by_touchdown!(SecuritiesOrders);

/// The state of one securities order, or of one part of a split or partly
/// executed order (`HIWSO` [Messages C.4.2.2.3]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecuritiesOrderState {
    pub(crate) depot: AccountRef,
    pub(crate) status: SecuritiesOrderStatus,
    pub(crate) split: bool,
    pub(crate) changeable: bool,
    pub(crate) order: SecuritiesOrderRef,
    pub(crate) recorded: Option<(Date, Option<Time>)>,
    pub(crate) valid_until: Option<(Date, Option<Time>)>,
    pub(crate) order_copy: Option<Payload>,
    pub(crate) decided: Option<(Date, Option<Time>)>,
    pub(crate) execution_notice: Option<Payload>,
    pub(crate) settlement: Option<Payload>,
}

impl SecuritiesOrderState {
    /// The state as `HIWSO` reports it. Its order copy keeps the MT 502 as
    /// sent, with `A:23G:` "/COPY" [Messages C.4.2.2.3].
    fn read(hiwso: HiwsoV5, answer: &AnswerCx<'_, '_>) -> Result<Self, Error> {
        let (order_copy, decided) = match hiwso.display {
            Some(display) => (
                Some(Payload::new(PayloadFormat::Mt502, display.order.into_bytes())),
                display.date.map(|date| (date, display.time)),
            ),
            None => (None, None),
        };
        Ok(Self {
            depot: convert::depot(&hiwso.depot, answer)?,
            status: hiwso.status,
            split: hiwso.split,
            changeable: hiwso.changeable,
            order: SecuritiesOrderRef {
                order_id: convert::order_id(hiwso.order_id),
                order_number: convert::order_number(hiwso.order_number),
            },
            recorded: convert::moment(hiwso.recorded),
            valid_until: convert::moment(hiwso.valid_until),
            order_copy,
            decided,
            execution_notice: convert::payload(PayloadFormat::Mt513, hiwso.execution_notice),
            settlement: convert::payload(PayloadFormat::Mt515, hiwso.settlement),
        })
    }

    /// The depot of the order.
    pub fn depot(&self) -> &AccountRef {
        &self.depot
    }

    /// The state.
    pub fn status(&self) -> SecuritiesOrderStatus {
        self.status
    }

    /// Whether the order was split into several orders before execution
    /// ("Ordersplitt").
    pub fn is_split(&self) -> bool {
        self.split
    }

    /// Whether the order can still be changed ("Order änderbar").
    pub fn is_changeable(&self) -> bool {
        self.changeable
    }

    /// The order, as a change or a cancellation names it.
    pub fn order(&self) -> &SecuritiesOrderRef {
        &self.order
    }

    /// When the bank recorded the order ("Vormerkungszeitpunkt").
    pub fn recorded(&self) -> Option<(Date, Option<Time>)> {
        self.recorded
    }

    /// Until when the order is valid ("Gültigkeitszeitpunkt").
    pub fn valid_until(&self) -> Option<(Date, Option<Time>)> {
        self.valid_until
    }

    /// The copy of the order, an MT 502
    /// ([`PayloadFormat::Mt502`]),
    /// where asked for.
    pub fn order_copy(&self) -> Option<&Payload> {
        self.order_copy.as_ref()
    }

    /// When the bank accepted or refused the order, with the copy.
    pub fn decided(&self) -> Option<(Date, Option<Time>)> {
        self.decided
    }

    /// The execution notice, MT 513, where executed.
    pub fn execution_notice(&self) -> Option<&Payload> {
        self.execution_notice.as_ref()
    }

    /// The settlement, MT 515, where settled.
    pub fn settlement(&self) -> Option<&Payload> {
        self.settlement.as_ref()
    }
}
