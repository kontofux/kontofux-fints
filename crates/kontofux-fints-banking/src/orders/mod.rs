//! Orders from plain fields, two steps (docs/API.md §3.5):
//! `prepare_*` does every check that needs no I/O and writes the document,
//! then `submit` sends exactly that.

mod bytes;
pub(crate) mod checks;
mod credit;
mod debit;
mod document;
mod exemption;
mod held;
mod prepared;
mod recipe;
mod returned;
mod summary;
mod transfer;
mod trusted;

use kontofux_fints::error::{NotOffered, SetupRequired};
use kontofux_fints::op::{Payload, PayloadFormat};
use kontofux_fints::setup::Setup;
use kontofux_fints::state::{AccessState, Account, Availability, SepaOrder, Service};
use kontofux_fints::types::{AccountRef, Date, SegmentId, SepaDescriptor};
use kontofux_fints_formats::bridge;

pub(crate) use self::checks::DocumentId;
pub(crate) use self::credit::{
    batch, change_scheduled, change_standing_order, internal, scheduled, standing_order, transfer,
};
pub use self::debit::{DebitCollection, DirectDebit};
pub(crate) use self::debit::{debit, debits};
pub use self::exemption::ExemptionOrderSummary;
pub(crate) use self::exemption::{
    change_exemption_order, create_exemption_order, delete_exemption_order, is_listed_exemption,
};
pub use self::held::Effective;
pub(crate) use self::held::{delete_scheduled, delete_standing_order, suspend_standing_order};
use self::prepared::Binding;
pub(crate) use self::prepared::submit;
pub use self::prepared::{FieldConversion, PreparedOrder};
use self::recipe::{Inputs, Recipe};
pub use self::returned::DebitReturnSummary;
pub(crate) use self::returned::return_debit;
pub use self::summary::{CollectionSummary, DebitMandate, OrderKind, OrderSummary, Payment};
pub use self::transfer::{BatchOptions, Speed, Transfer};
pub use self::trusted::TrustedPayeeSummary;
pub(crate) use self::trusted::{add_trusted_payee, change_trusted_payee, is_listed_payee, remove_trusted_payee};
use crate::error::Error;
use crate::plan::Request;

/// What preparing an order needs of the access.
pub(crate) struct Ready<'a> {
    pub(crate) state: &'a AccessState,
    pub(crate) setup: &'a Setup,
    pub(crate) today: Date,
    pub(crate) id: DocumentId,
    /// Accepted orders, orders in doubt, and the record's capacity.
    pub(crate) record: (usize, usize, usize),
}

impl Ready<'_> {
    /// Refuses what the bank does not offer or the user parameter data do
    /// not permit for `account`, before anything is written; and every
    /// order while the record is full.
    pub(crate) fn offered(&self, service: Service, account: &Account) -> Result<(), Error> {
        self.capacity()?;
        match self.state.capabilities().service(service, Some(account)) {
            Availability::NotOffered => Err(Error::NotOffered(NotOffered::Transaction { segment: segment(service) })),
            _ => Ok(()),
        }
    }
}

impl Ready<'_> {
    /// Refuses every order before synchronisation and while the record is
    /// full.
    pub(crate) fn capacity(&self) -> Result<(), Error> {
        if self.state.bank().is_none() {
            return Err(Error::Setup(SetupRequired::Synchronization));
        }
        let (accepted, in_doubt, limit) = self.record;
        checks::capacity(accepted, in_doubt, limit)
    }
}

/// The request segment that names `service` in an error.
fn segment(service: Service) -> SegmentId {
    SegmentId::from_static(match service {
        Service::InstantTransfer => "HKIPZ",
        Service::InternalTransfer => "HKCUM",
        Service::ScheduledTransfer => "HKCSE",
        Service::BatchTransfer => "HKCCM",
        Service::InstantBatchTransfer => "HKIPM",
        Service::StandingOrders => "HKCDE",
        Service::DirectDebitCore => "HKDSE",
        Service::DirectDebitB2b => "HKBSE",
        _ => "HKCCS",
    })
}

/// Where the schema of a document comes from.
#[derive(Clone, Copy)]
pub(crate) enum Schemas<'a> {
    /// The schemas the bank accepts for the order (the transaction's own
    /// list, else `HISPAS`), the best one this library writes.
    Offered(SepaOrder),
    /// The schema of an order as the bank listed it: a change keeps it.
    Listed(&'a Payload),
}

impl Schemas<'_> {
    /// The descriptors to choose from.
    fn descriptors(self, state: &AccessState) -> Vec<SepaDescriptor> {
        match self {
            Self::Offered(order) => state.capabilities().sepa_schemas(order),
            Self::Listed(payload) => match payload.format() {
                PayloadFormat::Sepa(descriptor) => vec![descriptor.clone()],
                _ => Vec::new(),
            },
        }
    }
}

impl Ready<'_> {
    /// The pain.001 schema of an order of `kind`, as the bank spells it.
    pub(crate) fn pain001(&self, schemas: Schemas<'_>, kind: OrderKind) -> Result<SepaDescriptor, Error> {
        let accepted = schemas.descriptors(self.state);
        bridge::choose_pain001(&accepted).map(|(_, descriptor)| descriptor.clone()).ok_or_else(|| no_schema(kind))
    }

    /// The pain.008 schema, likewise.
    pub(crate) fn pain008(&self, schemas: Schemas<'_>, kind: OrderKind) -> Result<SepaDescriptor, Error> {
        let accepted = schemas.descriptors(self.state);
        bridge::choose_pain008(&accepted).map(|(_, descriptor)| descriptor.clone()).ok_or_else(|| no_schema(kind))
    }

    /// The prepared order of `inputs` for the user's `account`.
    pub(crate) fn prepare<O: Request>(
        &self,
        account: &Account,
        descriptor: SepaDescriptor,
        inputs: Inputs,
    ) -> Result<PreparedOrder<O>, Error> {
        self.prepare_for(account.reference(), account.holder(), Some(descriptor), inputs)
    }

    /// The prepared order of `inputs` for `account`, held by `holder`, its
    /// document (if it writes one) in the schema `descriptor`. The order is
    /// planned as submitting it would plan it, so that what the bank's
    /// parameters forbid is refused now, before the user reviews it.
    pub(crate) fn prepare_for<O: Request>(
        &self,
        account: &AccountRef,
        holder: &str,
        descriptor: Option<SepaDescriptor>,
        inputs: Inputs,
    ) -> Result<PreparedOrder<O>, Error> {
        let binding = Binding::of(self.setup.access(), self.state);
        let (account, holder) = (account.clone(), holder.to_owned());
        let prepared =
            PreparedOrder::from_recipe(Recipe { binding, id: self.id, account, holder, descriptor, inputs })?;
        kontofux_fints::op::preflight(prepared.order(), self.setup, self.state)?;
        Ok(prepared)
    }
}

/// The bank accepts no schema of the order that this library writes.
fn no_schema(kind: OrderKind) -> Error {
    let what = match kind {
        OrderKind::DirectDebit | OrderKind::DebitBatch => "a pain.008 schema this library writes",
        _ => "a pain.001 schema this library writes",
    };
    Error::NotOffered(NotOffered::NotAllowed { segment: SegmentId::from_static("HISPAS"), what })
}

/// The holder's name the user parameter data give for `account`; empty if
/// they do not list it.
fn holder_of(state: &AccessState, account: &AccountRef) -> String {
    let same = |listed: &AccountRef| match (listed.iban(), account.iban()) {
        (Some(listed), Some(asked)) => listed == asked,
        _ => listed == account,
    };
    let accounts = state.user().map(|user| user.accounts()).unwrap_or_default();
    let holder = accounts.iter().find(|listed| same(listed.reference())).map(|listed| listed.holder());
    holder.unwrap_or_default().to_owned()
}
