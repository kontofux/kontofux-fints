//! The entries the bank listed in the open dialog that an order may name
//! by the bank's id: the trusted payees and the exemption orders.
//!
//! An id counts only for the login that listed it, and a short one (`1`,
//! `2`) means another entry with another login. Where the application read
//! the list in the dialog, an order on an entry that is not in it as shown
//! is refused before it is sent. An order takes its entry out of the list:
//! what the bank has afterwards, only a new list says.

use kontofux_fints::feedback::{Diagnostic, Reply};
use kontofux_fints::op::{
    ChangeExemptionOrder, ChangeTrustedPayee, DeleteExemptionOrder, ExemptionOrders, Operation, OrderReceipt, Paged,
    RemoveTrustedPayee, TrustedPayees,
};

use crate::error::incomplete::reported;
use crate::error::{Error, Field, FieldError, FieldProblem};
use crate::orders::{PreparedOrder, is_listed_exemption, is_listed_payee};
use crate::pages::List;
use crate::plan::{Call, Facade, Need, Plan, Request, Single, Start, Steps, Turn, sealed};

/// The entries of the last list read in the open dialog, if one was.
pub(crate) struct Entries<T>(Option<Read<T>>);

struct Read<T> {
    entries: Vec<T>,
    /// Whether every entry of the list could be read.
    complete: bool,
}

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Clone> Entries<T> {
    /// Forgets the list: its dialog is closed, or a new one is being read,
    /// and whatever becomes of that, the older one no longer counts.
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    fn keep(&mut self, entries: &[T], diagnostics: &[Diagnostic]) {
        self.0 = Some(Read { entries: entries.to_vec(), complete: reported(diagnostics).is_empty() });
    }

    /// Forgets the entries an order that goes out may change (`same`): a
    /// second order from the same view is refused until the list is read
    /// again, whatever becomes of the first.
    fn forget(&mut self, same: impl Fn(&T) -> bool) {
        if let Some(read) = &mut self.0 {
            read.entries.retain(|entry| !same(entry));
        }
    }

    /// Refuses an order on an entry the list does not have as the order
    /// shows it (`same`). Without a list there is nothing to compare.
    fn check(&self, field: Field, same: impl Fn(&T) -> bool) -> Result<(), FieldError> {
        match &self.0 {
            Some(read) if !read.entries.iter().any(same) => {
                let problem = if read.complete { FieldProblem::NotListed } else { FieldProblem::ListIncomplete };
                Err(FieldError::new(field, problem))
            }
            _ => Ok(()),
        }
    }
}

/// The part of the facade's state that keeps a list.
type Kept<T> = fn(&mut Facade) -> &mut Entries<T>;

/// The plan of a listing whose entries later orders of the dialog name.
struct Listing<O: Request, T> {
    list: Plan<O>,
    kept: Kept<T>,
}

impl<O: Request<Value = Vec<T>>, T: Clone + 'static> Steps<O> for Listing<O, T> {
    fn answer(&mut self, reply: Reply<O::Output>) -> Result<Turn<O>, Error> {
        self.list.answer(reply)
    }

    fn begin(&self, facade: &mut Facade) {
        (self.kept)(facade).clear();
    }

    fn remember(&self, reply: &Reply<Vec<T>>, facade: &mut Facade) {
        (self.kept)(facade).keep(reply.value(), reply.diagnostics());
    }
}

/// The call that lists what `request` asks for, all pages, and keeps the
/// entries for the orders of the dialog.
fn list<O, T>(request: O, max_pages: u32, kept: Kept<T>) -> Result<Start<O>, Error>
where
    O: Paged<Output = Vec<T>> + Request<Value = Vec<T>>,
    T: Clone + Send + 'static,
{
    let Start { need, plan, call } = List::start(request, max_pages)?;
    Ok(Start { need, plan: Box::new(Listing { list: plan, kept }), call })
}

/// `trusted_payees`.
pub(crate) fn trusted_payees(request: TrustedPayees, max_pages: u32) -> Result<Start<TrustedPayees>, Error> {
    list(request, max_pages, |facade| &mut facade.trusted)
}

/// `exemption_orders`.
pub(crate) fn exemption_orders(request: ExemptionOrders, max_pages: u32) -> Result<Start<ExemptionOrders>, Error> {
    list(request, max_pages, |facade| &mut facade.exemptions)
}

/// The plan of an order on an entry: one request, one answer. `forget` takes
/// the entry out of the list when the request goes out.
struct OnEntry<F> {
    forget: F,
}

impl<O: Request<Value = <O as Operation>::Output>, F: Fn(&mut Facade) + Send + 'static> Steps<O> for OnEntry<F> {
    fn answer(&mut self, reply: Reply<O::Output>) -> Result<Turn<O>, Error> {
        Ok(Turn::Done(reply))
    }

    fn begin(&self, facade: &mut Facade) {
        (self.forget)(facade);
    }
}

/// Declares orders on an entry of a list that is kept in `$kept`: refused
/// where the list does not have the entry of the order (`$entry`) as shown
/// (`$is_listed`).
macro_rules! on_entries {
    ($($op:ty: $kept:ident, $field:expr, $entry:ident, $is_listed:path;)+) => {
        $(
            impl sealed::Sealed for $op {
                fn alone() -> Option<Plan<Self>> {
                    Some(Box::new(Single::new()))
                }

                fn submission(order: PreparedOrder<Self>, facade: &Facade, _: u32) -> Result<Start<Self>, Error> {
                    let shown = order.order.$entry().clone();
                    facade.$kept.check($field, |listed| $is_listed(listed, &shown))?;
                    // Every entry with the id: one of several years is listed for each.
                    let forget = move |facade: &mut Facade| facade.$kept.forget(|listed| listed.id() == shown.id());
                    Ok(Start::new(Need::Open, OnEntry { forget }, Call::Execute(order.order)))
                }
            }

            impl Request for $op {
                type Value = OrderReceipt;
            }
        )+
    };
}

on_entries! {
    ChangeTrustedPayee: trusted, Field::TrustedPayee, entry, is_listed_payee;
    RemoveTrustedPayee: trusted, Field::TrustedPayee, entry, is_listed_payee;
    ChangeExemptionOrder: exemptions, Field::ExemptionOrder, order, is_listed_exemption;
    DeleteExemptionOrder: exemptions, Field::ExemptionOrder, order, is_listed_exemption;
}
