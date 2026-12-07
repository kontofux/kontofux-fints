//! SEPA standing orders: create (`HKCDE`), list (`HKCDB`), modify
//! (`HKCDN`) and delete (`HKCDL`) [Messages C.10.2.3].
//!
//! A standing order is identified by the bank's order id
//! ("Auftragsidentifikation"). Modifying or deleting one starts from the
//! order as the bank lists it, because the standard asks the client to
//! fetch the current orders before changing one [Messages C.10.2.3].

mod change;
mod create;
mod delete;
mod list;
mod suspend;

pub use self::change::ModifyStandingOrder;
pub use self::create::CreateStandingOrder;
pub use self::delete::DeleteStandingOrder;
pub use self::list::StandingOrders;
pub use self::suspend::SuspendStandingOrder;

use super::schedule::{ScheduleUnit, StandingOrderSchedule};
use crate::error::{Error, NotOffered};
use crate::payload::{Payload, PayloadFormat};
use crate::types::{AccountRef, Amount, Date, InvalidReason, InvalidValue, OrderId, SegmentId, SepaDescriptor, Time};
use crate::v3::segment::EncodeError;
use crate::v3::segment::business::standing::{
    HicdbV1, HicdbV2, MonthDays, MonthlyRhythms, StandingOrderDetails, Suspension as ListedSuspension, SuspensionEnd,
    TimeUnit, Weekdays, WeeklyRhythms,
};
use crate::v3::segment::element::Num;

/// A standing order as the bank lists it (`HICDB`) [Messages C.10.2.3.4]:
/// as it would be executed next; or as the application knows it by its
/// order id ([`StandingOrder::from_order_id`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandingOrder {
    account: AccountRef,
    order_id: Option<OrderId>,
    document: Option<Payload>,
    schedule: StandingOrderSchedule,
    /// "Ausführungsuhrzeit" of Dauerauftragdetails version 4 (`HICDB` 2),
    /// sent back unchanged by a deletion in version 2.
    time: Option<Time>,
    suspension: Option<Suspension>,
    changeable: Option<bool>,
    suspendable: Option<bool>,
    deletable: Option<bool>,
}

impl StandingOrder {
    /// A standing order of `account` known only by the bank's id and its
    /// schedule as the application knows them, without listing it again:
    /// from the receipt of its creation
    /// ([`OrderReceipt::order_id`](crate::op::OrderReceipt::order_id)) or
    /// from an earlier listing the application kept.
    ///
    /// It can be changed like a listed one (the change carries the whole new
    /// payment, [`ModifyStandingOrder`]; the schedule given here is the one
    /// a change is compared with, for what the bank allows to change). It
    /// can be deleted ([`DeleteStandingOrder`], with `schedule` as the
    /// order's details) where the bank does not ask for the order's data
    /// with the deletion ("Senden der Auftragsdaten erforderlich" `N` in
    /// `HICDLS` [Messages C.10.2.3.6]); where it does, and for a suspension
    /// ([`SuspendStandingOrder`], which always carries the listed order),
    /// it is refused before sending ([`NotOffered`]): list the orders then,
    /// or give the order the document it was listed with
    /// ([`Self::with_document`]).
    pub fn from_order_id(account: AccountRef, order_id: OrderId, schedule: StandingOrderSchedule) -> Self {
        Self {
            account,
            order_id: Some(order_id),
            document: None,
            schedule,
            time: None,
            suspension: None,
            changeable: None,
            suspendable: None,
            deletable: None,
        }
    }

    /// The order with the document the bank listed it with (`HICDB`) and
    /// the application kept: a deletion and a suspension of an order known
    /// by its id ([`Self::from_order_id`]) send it back as the bank asks
    /// [Messages C.10.2.3.3, C.10.2.3.6], under the schema `document` names.
    #[must_use]
    pub fn with_document(mut self, document: Payload) -> Self {
        self.document = Some(document);
        self
    }

    /// The order with its execution time ("Ausführungsuhrzeit" of `HICDB`
    /// version 2), which a deletion in version 2 sends back.
    #[must_use]
    pub fn with_execution_time(mut self, time: Time) -> Self {
        self.time = Some(time);
        self
    }

    /// The execution time the bank listed ("Ausführungsuhrzeit" of `HICDB`
    /// version 2); `None` for version 1.
    pub fn execution_time(&self) -> Option<Time> {
        self.time
    }

    /// The account the order debits.
    pub fn account(&self) -> &AccountRef {
        &self.account
    }

    /// The bank's id of the order, needed to modify or delete it. A bank
    /// that assigns none cannot have the order changed by FinTS.
    pub fn order_id(&self) -> Option<&OrderId> {
        self.order_id.as_ref()
    }

    /// The order's pain.001 document, as the next execution would be;
    /// `None` for an order known only by its id
    /// ([`StandingOrder::from_order_id`]).
    pub fn document(&self) -> Option<&Payload> {
        self.document.as_ref()
    }

    /// When the order is executed.
    pub fn schedule(&self) -> &StandingOrderSchedule {
        &self.schedule
    }

    /// The suspension in effect, if the bank reports one ("Aussetzung").
    pub fn suspension(&self) -> Option<&Suspension> {
        self.suspension.as_ref()
    }

    /// Whether the bank allows changing this order ("Auftrag änderbar").
    /// `None`: the bank did not say, which the standard reads as "no"
    /// [Formals B.4.1, `jn`]; the bank's answer to a change is what counts.
    pub fn changeable(&self) -> Option<bool> {
        self.changeable
    }

    /// Whether the bank allows suspending this order ("Auftrag
    /// aussetzbar"); `None` as for [`Self::changeable`].
    pub fn suspendable(&self) -> Option<bool> {
        self.suspendable
    }

    /// Whether the bank allows deleting this order ("Auftrag löschbar");
    /// `None` as for [`Self::changeable`].
    pub fn deletable(&self) -> Option<bool> {
        self.deletable
    }
}

/// A suspension of a standing order, as the bank lists it ("Aussetzung")
/// [Messages D, "Aussetzung"]: the order is not executed, or executed with
/// another amount, from one execution date to another or for a number of
/// executions, optionally every year again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspension {
    yearly: bool,
    from: Option<Date>,
    until: Option<Date>,
    count: Option<u8>,
    amount: Option<Amount>,
}

impl Suspension {
    /// A suspension of the executions up to and including `last`
    /// ("Aussetzen bis"), from the next one on.
    pub fn up_to(last: Date) -> Self {
        Self { yearly: false, from: None, until: Some(last), count: None, amount: None }
    }

    /// A suspension of `count` executions (1 to 99, "Anzahl
    /// Aussetzungen"), from the next one on.
    ///
    /// # Errors
    ///
    /// [`InvalidValue`] naming the value if it breaks the rules above.
    pub fn times(count: u8) -> Result<Self, InvalidValue> {
        if !(1..=99).contains(&count) {
            return Err(InvalidValue::new("number of suspended executions", InvalidReason::OutOfRange));
        }
        Ok(Self { yearly: false, from: None, until: None, count: Some(count), amount: None })
    }

    /// The same suspension from the execution on `first` on ("Aussetzen
    /// von") instead of the next.
    #[must_use]
    pub fn starting(mut self, first: Date) -> Self {
        self.from = Some(first);
        self
    }

    /// The same suspension every year again ("Aussetzung jährlich
    /// wiederkehrend"), where the bank allows it.
    #[must_use]
    pub fn every_year(mut self) -> Self {
        self.yearly = true;
        self
    }

    /// The same suspension, executing `amount` meanwhile instead of nothing
    /// ("Abweichender Betrag"), where the bank allows it. The standard's
    /// way to revoke a suspension is another one of the same period with
    /// the order's own amount [Messages C.10.2.3.3].
    #[must_use]
    pub fn paying(mut self, amount: Amount) -> Self {
        self.amount = Some(amount);
        self
    }

    /// The group "Aussetzung" (version 3) [Messages D].
    fn wire(&self) -> Result<ListedSuspension, Error> {
        let invalid = || Error::Invalid(EncodeError::Invalid { field: "suspension" });
        let end = match (self.until, self.count) {
            (Some(until), _) => SuspensionEnd::Until(until),
            (None, Some(count)) => SuspensionEnd::Count(Num::new(u64::from(count)).map_err(|_| invalid())?),
            (None, None) => return Err(invalid()),
        };
        Ok(ListedSuspension {
            yearly: self.yearly,
            from: self.from,
            end,
            different_amount: self.amount.map(crate::op::payment::btg),
        })
    }

    /// Whether the suspension recurs every year ("Aussetzung jährlich
    /// wiederkehrend").
    pub fn is_yearly(&self) -> bool {
        self.yearly
    }

    /// The first execution suspended ("Aussetzen von"); `None`: the next.
    pub fn from(&self) -> Option<Date> {
        self.from
    }

    /// The last execution suspended ("Aussetzen bis"), if the suspension is
    /// given by dates.
    pub fn until(&self) -> Option<Date> {
        self.until
    }

    /// How many executions are suspended ("Anzahl Aussetzungen"), if the
    /// suspension is given by a count.
    pub fn count(&self) -> Option<u8> {
        self.count
    }

    /// The amount executed instead of the order's while it is suspended
    /// ("Abweichender Betrag"); `None`: not executed at all.
    pub fn amount(&self) -> Option<Amount> {
        self.amount
    }
}

impl StandingOrder {
    /// The order as `HICDB` lists it; `None` for an account or schedule the
    /// library cannot represent.
    fn listed(hicdb: HicdbV1) -> Option<Self> {
        let account = account(&hicdb.account)?;
        let schedule = schedule(&hicdb.details).ok()?;
        Some(Self {
            account,
            order_id: hicdb.order_id.map(|id| OrderId::from_wire(id.as_str().to_owned())),
            document: Some(Payload::new(PayloadFormat::Sepa(hicdb.descriptor), hicdb.document.into_bytes())),
            schedule,
            time: None,
            suspension: hicdb.suspension.map(Suspension::listed),
            changeable: hicdb.changeable,
            suspendable: hicdb.suspendable,
            deletable: hicdb.deletable,
        })
    }

    /// The order as `HICDB` version 2 lists it, with its execution time.
    fn listed_v2(hicdb: HicdbV2) -> Option<Self> {
        let time = hicdb.details.time;
        Some(Self { time, ..Self::listed(hicdb.into())? })
    }

    /// The schema the bank listed the order in; `None` for an order known
    /// only by its id.
    fn descriptor(&self) -> Option<&SepaDescriptor> {
        match self.document.as_ref()?.format() {
            PayloadFormat::Sepa(descriptor) => Some(descriptor),
            _ => None,
        }
    }
}

impl Suspension {
    fn listed(listed: ListedSuspension) -> Self {
        let (until, count) = match listed.end {
            SuspensionEnd::Until(date) => (Some(date), None),
            SuspensionEnd::Count(count) => (None, u8::try_from(count.get()).ok()),
        };
        Self {
            yearly: listed.yearly,
            from: listed.from,
            until,
            count,
            amount: listed.different_amount.map(|btg| Amount { value: btg.value, currency: btg.currency }),
        }
    }
}

/// The account of a `kti` (Messages B.3.2), by IBAN or national number.
pub(crate) fn account(kti: &crate::v3::segment::group::Kti) -> Option<AccountRef> {
    match (&kti.iban, &kti.number, &kti.bank) {
        (Some(iban), _, _) => Some(AccountRef::sepa(iban.clone(), kti.bic.clone())),
        (None, Some(number), Some(bank)) => {
            let bank = crate::state::bank_code(bank)?;
            AccountRef::national(number.as_str(), kti.subaccount.as_ref().map(|sub| sub.as_str()), bank).ok()
        }
        _ => None,
    }
}

/// "Dauerauftragdetails" as the library reads them.
fn schedule(details: &StandingOrderDetails) -> Result<StandingOrderSchedule, InvalidValue> {
    let (every, day) = (narrow(details.rhythm.get()), narrow(details.day.get()));
    let schedule = match details.unit {
        TimeUnit::Month => StandingOrderSchedule::monthly(details.first, every, day)?,
        TimeUnit::Week => StandingOrderSchedule::weekly(details.first, every, day)?,
        TimeUnit::Other(_) => return Err(InvalidValue::new("time unit", InvalidReason::OutOfRange)),
    };
    Ok(match details.last {
        Some(last) => schedule.until(last),
        None => schedule,
    })
}

fn narrow(value: u64) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

/// A schedule as "Dauerauftragdetails" (group version 3) [Messages D].
fn details(schedule: &StandingOrderSchedule) -> Result<StandingOrderDetails, Error> {
    let number =
        |value: u8| Num::new(u64::from(value)).map_err(|_| Error::Invalid(EncodeError::Invalid { field: "schedule" }));
    Ok(StandingOrderDetails {
        first: schedule.first(),
        unit: match schedule.unit() {
            ScheduleUnit::Monthly => TimeUnit::Month,
            ScheduleUnit::Weekly => TimeUnit::Week,
        },
        rhythm: number(schedule.every())?,
        day: number(schedule.day())?,
        last: schedule.last(),
    })
}

/// The rhythms and days a bank allows for standing orders, from its
/// parameters ("Turnus in Monaten", "Ausführungstage pro Monat", "Turnus in
/// Wochen", "Ausführungstage pro Woche") [Messages C.10.2.3.1, D].
struct AllowedSchedules<'a> {
    monthly_rhythms: &'a MonthlyRhythms,
    month_days: &'a MonthDays,
    weekly_rhythms: Option<&'a WeeklyRhythms>,
    weekdays: Option<&'a Weekdays>,
}

impl AllowedSchedules<'_> {
    /// Refuses a schedule the bank does not allow before sending. Weekly
    /// orders need the weekly lists; a list without values allows all.
    fn check(&self, schedule: &StandingOrderSchedule, segment: SegmentId) -> Result<(), Error> {
        let has = |values: Option<&[u8]>, value: u8| values.is_none_or(|values| values.contains(&value));
        let allowed = match schedule.unit() {
            ScheduleUnit::Monthly => {
                has(self.monthly_rhythms.values(), schedule.every()) && has(self.month_days.values(), schedule.day())
            }
            ScheduleUnit::Weekly => match (self.weekly_rhythms, self.weekdays) {
                (Some(rhythms), Some(days)) => {
                    has(rhythms.values(), schedule.every()) && has(days.values(), schedule.day())
                }
                _ => false,
            },
        };
        if allowed {
            Ok(())
        } else {
            Err(Error::NotOffered(NotOffered::NotAllowed { segment, what: "this rhythm or day of execution" }))
        }
    }
}
