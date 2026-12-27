//! Transfers to the accounts the bank keeps as recipients ("SEPA-Übertrag"
//! [Messages C.10.2.8.2]): listing the accounts, and submitting a transfer
//! only to one of them.
//!
//! "Vor der Überweisung auf ein Empfängerkonto hat eine Abholung des
//! aktuellen Bestandes zu erfolgen": a transfer goes out only if the bank
//! named its recipient in this very dialog. Where the application listed
//! the accounts in it, the last list decides ([`Recipients`]); otherwise the
//! submission fetches the list first ([`Submission`]), never in a way that
//! could make the bank ask for a TAN, because the only challenge of a
//! submission is the order's.

use kontofux_fints::error::NotOffered;
use kontofux_fints::feedback::{Diagnostic, FeedbackSet, Reply, ReturnCode};
use kontofux_fints::op::{InternalTransfer, OrderReceipt, RecipientAccount, RecipientAccounts};
use kontofux_fints::sca::Step;
use kontofux_fints::state::Account;
use kontofux_fints::types::{AccountRef, Bic, SegmentId};

use crate::error::incomplete::reported;
use crate::error::{Error, Field, FieldError, FieldProblem};
use crate::orders::{Payment, PreparedOrder};
use crate::pages::{List, Pages};
use crate::plan::{Call, Facade, Need, Outcome, Plan, Request, Single, Start, Steps, Turn, sealed};

/// The recipients the bank listed in the open dialog, per account.
#[derive(Default)]
pub(crate) struct Recipients(Vec<(AccountRef, Known)>);

/// The recipients of one account as the bank last listed them.
struct Known {
    accounts: Vec<AccountRef>,
    /// Whether every entry of the list could be read. An account that is
    /// among those read is a recipient either way; one that is not may be
    /// one only if this is `false`.
    complete: bool,
}

impl Known {
    fn of(listed: &[RecipientAccount], diagnostics: &[Diagnostic]) -> Self {
        Self {
            accounts: listed.iter().map(|recipient| recipient.account().clone()).collect(),
            complete: reported(diagnostics).is_empty(),
        }
    }

    /// Refuses `payee` unless the bank listed it, with the BIC the bank
    /// lists where it names one: "Es dürfen nur IBAN und BIC … eingestellt
    /// werden, die den Werten für Empfängerkonten entsprechen" [Messages
    /// C.10.2.8.2.2].
    fn check(&self, payee: &Payment) -> Result<(), FieldError> {
        let named: Vec<_> = self.accounts.iter().filter(|account| account.iban() == Some(payee.iban())).collect();
        if named.is_empty() {
            let problem = if self.complete { FieldProblem::NotListed } else { FieldProblem::ListIncomplete };
            return Err(FieldError::new(Field::PayeeIban, problem));
        }
        let same_bic = |account: &&AccountRef| match (payee.bic(), account.bic()) {
            (Some(sent), Some(listed)) => same_office(sent, listed),
            _ => true,
        };
        match named.iter().any(same_bic) {
            true => Ok(()),
            false => Err(FieldError::new(Field::PayeeBic, FieldProblem::NotListed)),
        }
    }
}

impl Recipients {
    /// Forgets every list: the dialog they were read in is closed.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// Forgets the list of `account`: a new one is being read, and whatever
    /// becomes of it, the older one no longer counts.
    fn forget(&mut self, account: &AccountRef) {
        self.0.retain(|(known, _)| !same_account(known, account));
    }

    /// Keeps the list the bank gave for `account`, instead of an older one.
    fn keep(&mut self, account: &AccountRef, listed: Known) {
        self.forget(account);
        self.0.push((account.clone(), listed));
    }

    /// The list of `account`, if it was read in this dialog.
    fn of(&self, account: &AccountRef) -> Option<&Known> {
        self.0.iter().find(|(known, _)| same_account(known, account)).map(|(_, listed)| listed)
    }
}

/// Whether two references name the same account: by IBAN where both have
/// one.
fn same_account(one: &AccountRef, other: &AccountRef) -> bool {
    match (one.iban(), other.iban()) {
        (Some(one), Some(other)) => one == other,
        _ => one == other,
    }
}

/// Whether two BICs name the same office: `XXX` is the primary office, as
/// is the form of eight characters.
fn same_office(one: &Bic, other: &Bic) -> bool {
    let office = |bic: &Bic| bic.as_str().strip_suffix("XXX").unwrap_or(bic.as_str()).to_owned();
    office(one) == office(other)
}

/// `recipient_accounts` of `account`.
pub(crate) fn recipient_accounts(account: &Account, max_pages: u32) -> Result<Start<RecipientAccounts>, Error> {
    let Start { need, plan, call } = List::start(RecipientAccounts::of(account), max_pages)?;
    Ok(Start { need, plan: Box::new(Listing { account: account.reference().clone(), list: plan }), call })
}

/// The plan of `recipient_accounts`: the pages, and what was read of the
/// list kept for the transfers of the dialog, also where entries could not
/// be read: a bank that gives the list only with a TAN would otherwise be
/// asked for it, and the user for a TAN, before every attempt.
struct Listing {
    account: AccountRef,
    list: Plan<RecipientAccounts>,
}

impl Steps<RecipientAccounts> for Listing {
    fn answer(&mut self, reply: Reply<Vec<RecipientAccount>>) -> Result<Turn<RecipientAccounts>, Error> {
        self.list.answer(reply)
    }

    fn begin(&self, facade: &mut Facade) {
        facade.recipients.forget(&self.account);
    }

    fn remember(&self, reply: &Reply<Vec<RecipientAccount>>, facade: &mut Facade) {
        facade.recipients.keep(&self.account, Known::of(reply.value(), reply.diagnostics()));
    }
}

impl Request for InternalTransfer {
    type Value = OrderReceipt;
}

impl sealed::Sealed for InternalTransfer {
    fn alone() -> Option<Plan<Self>> {
        Some(Box::new(Single::new()))
    }

    /// The transfer itself where the bank listed the recipients in this
    /// dialog, the list first otherwise.
    fn submission(order: PreparedOrder<Self>, facade: &Facade, max_pages: u32) -> Result<Start<Self>, Error> {
        let payee = order.summary.payments.into_iter().next();
        let payee = payee.ok_or_else(|| FieldError::new(Field::PayeeIban, FieldProblem::Missing))?;
        if let Some(listed) = facade.recipients.of(order.order.account()) {
            listed.check(&payee)?;
            return Ok(Start::new(Need::Open, Single::new(), Call::Execute(order.order)));
        }
        let request = RecipientAccounts::of(order.order.account().clone()).without_tan();
        let (pages, first) = Pages::start(request, max_pages, Vec::new())?;
        let submission = Submission { asking: Some((order.order, payee, pages)) };
        Ok(Start::new(Need::Open, submission, Call::Recipients(first)))
    }
}

/// The plan of a transfer whose recipients are not known yet: the list,
/// then the transfer if its recipient is in it. A failure before that is
/// one of a request that moves no money: the order was not sent.
struct Submission {
    /// The transfer, its recipient and the pages of the list; `None` once
    /// the transfer is on its way.
    asking: Option<(InternalTransfer, Payment, Pages<RecipientAccounts, Vec<RecipientAccount>>)>,
}

impl Steps<InternalTransfer> for Submission {
    fn answer(&mut self, reply: Reply<OrderReceipt>) -> Result<Turn<InternalTransfer>, Error> {
        Ok(Turn::Done(reply))
    }

    fn recipients(
        &mut self,
        outcome: Outcome<Vec<RecipientAccount>, RecipientAccounts>,
    ) -> Result<Turn<InternalTransfer>, Error> {
        let (transfer, payee, mut pages) = self.asking.take().ok_or(Error::Busy)?;
        // A request `without_tan` never returns a challenge.
        let Step::Done(reply) = outcome.map_err(needs_tan)? else { return Err(Error::Busy) };
        let take = |recipients: &mut Vec<RecipientAccount>, page: Vec<RecipientAccount>| {
            recipients.extend(page);
            Ok(())
        };
        if let Some(next) = pages.page(reply, take)? {
            self.asking = Some((transfer, payee, pages));
            return Ok(Turn::Call(Call::Recipients(next)));
        }
        let (listed, said) = pages.finish();
        Known::of(&listed, said.diagnostics()).check(&payee)?;
        Ok(Turn::Call(Call::Execute(transfer)))
    }
}

/// The error of a list the bank gives only with strong authentication: the
/// same whether its `HIPINS` says so, which refuses the list before it is
/// sent, or its answer (9075) although `HIPINS` exempts the list. Either way
/// the application has to read the list itself.
fn needs_tan(error: kontofux_fints::Error) -> Error {
    let demanded = |feedback: &FeedbackSet| feedback.contains(ReturnCode::SCA_MISSING);
    match error.feedback().is_some_and(demanded) {
        true => Error::NotOffered(NotOffered::AuthenticationRequired { segment: SegmentId::from_static("HKCUB") }),
        false => error.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bic_with_and_without_its_primary_office_is_the_same() {
        let bic = |text| Bic::parse(text).unwrap();
        assert!(same_office(&bic("TESTDEFF"), &bic("TESTDEFFXXX")));
        assert!(same_office(&bic("TESTDEFF123"), &bic("TESTDEFF123")));
        assert!(!same_office(&bic("TESTDEFF"), &bic("TESTDEFF123")));
    }
}
