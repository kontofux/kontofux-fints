//! Electronic statements: fetched and handed over first, acknowledged
//! afterwards.
//!
//! A bank that wants statements acknowledged ("Quittierung benötigt")
//! regards them as delivered once it has the acknowledgement (`HKQTG`),
//! which refers to "the immediately preceding answer of the bank within a
//! dialog" [Messages C.9.4]. So the facade never acknowledges by itself:
//! [`statement_documents`](crate::blocking::Bank::statement_documents)
//! returns the documents of the pages up to the first answer that needs an
//! acknowledgement, the application stores them, and
//! [`acknowledge_documents`](crate::blocking::Bank::acknowledge_documents)
//! sends the acknowledgement as the very next message. Documents that were
//! never acknowledged are delivered again by the bank: nothing can get
//! lost. A statement the application could not store is left out of the
//! acknowledgement ([`Documents::leave_at_bank`]): one `HKQTG` per
//! statement acknowledges the others, and the bank delivers that one
//! again.

use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{AcknowledgeStatements, ElectronicStatement, ElectronicStatements, StatementReceipt};
use kontofux_fints::sca::Challenge;
use kontofux_fints::state::Account;
use kontofux_fints::types::SegmentId;

use crate::error::Error;
use crate::pages::Pages;
use crate::plan::{Call, Flow, Need, Plan, Request, Start, Steps, Turn, sealed};

/// Electronic statements the bank delivered, as PDF documents with what
/// the bank says about them, and whether they must be acknowledged.
pub struct Documents {
    statements: Vec<ElectronicStatement>,
    acknowledgement: Option<AcknowledgeStatements>,
    /// The statements the application left at the bank, by index.
    left: Vec<usize>,
    more: bool,
    exchange: u64,
}

impl Documents {
    /// The statements, in the bank's order: period, number, file name and
    /// the document itself ([`ElectronicStatement::document`]).
    pub fn statements(&self) -> &[ElectronicStatement] {
        &self.statements
    }

    /// Whether the bank wants the statements acknowledged: store them, then
    /// call [`acknowledge_documents`](crate::blocking::Bank::acknowledge_documents)
    /// before anything else. Unacknowledged statements are delivered again.
    pub fn needs_acknowledgement(&self) -> bool {
        self.acknowledgement.is_some()
    }

    /// Whether the bank has more new statements than these: after the
    /// acknowledgement, call `statement_documents` again.
    pub fn has_more(&self) -> bool {
        self.more
    }

    /// Leaves the statement at `index` of [`Documents::statements`] out of
    /// the acknowledgement, because the application could not store it:
    /// [`acknowledge_documents`](crate::blocking::Bank::acknowledge_documents)
    /// acknowledges the others only, and the bank delivers this one again.
    /// An index beyond the statements changes nothing.
    pub fn leave_at_bank(&mut self, index: usize) {
        if index < self.statements.len() && !self.left.contains(&index) {
            self.left.push(index);
        }
    }

    /// The receipts to send: those of the statements not left at the bank.
    fn receipts(&self) -> Vec<StatementReceipt> {
        let left: Vec<&StatementReceipt> =
            self.left.iter().filter_map(|index| self.statements.get(*index)?.receipt()).collect();
        let all = self.acknowledgement.as_ref().map_or(&[][..], AcknowledgeStatements::receipts);
        all.iter().filter(|receipt| !left.contains(receipt)).cloned().collect()
    }
}

impl std::fmt::Debug for Documents {
    /// Counts only: the statements are the user's data.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Documents")
            .field("statements", &self.statements.len())
            .field("needs_acknowledgement", &self.needs_acknowledgement())
            .field("has_more", &self.more)
            .finish()
    }
}

/// The plan of `statement_documents`.
pub(crate) struct DocumentSteps {
    pages: Option<Pages<ElectronicStatements, Vec<ElectronicStatement>>>,
    acknowledgement: Option<AcknowledgeStatements>,
    more: bool,
}

/// `statement_documents` of `account`: PDF (`HKEKP`, or `HKEKA` with the
/// printable format where the bank offers no `HKEKP`).
pub(crate) fn statement_documents(account: &Account, max_pages: u32) -> Result<Start<ElectronicStatements>, Error> {
    let (pages, first) = Pages::start(ElectronicStatements::pdf(account), max_pages, Vec::new())?;
    let plan = DocumentSteps { pages: Some(pages), acknowledgement: None, more: false };
    Ok(Start::new(Need::Open, plan, Call::Execute(first)))
}

impl Steps<ElectronicStatements> for DocumentSteps {
    /// Follows the touchdown points until an answer needs an
    /// acknowledgement: that must be the next message, so the documents
    /// go to the application first.
    fn answer(&mut self, reply: Reply<Vec<ElectronicStatement>>) -> Result<Turn<ElectronicStatements>, Error> {
        let pages = self.pages.as_mut().ok_or(Error::Busy)?;
        self.acknowledgement = AcknowledgeStatements::of(reply.value());
        let take = |gathered: &mut Vec<ElectronicStatement>, page: Vec<ElectronicStatement>| {
            gathered.extend(page);
            Ok(())
        };
        let next = pages.page(reply, take)?;
        match next {
            Some(next) if self.acknowledgement.is_none() => Ok(Turn::Call(Call::Execute(next))),
            next => {
                self.more = next.is_some();
                let (statements, said) = self.pages.take().ok_or(Error::Busy)?.finish();
                let (acknowledgement, more) = (self.acknowledgement.take(), self.more);
                Ok(Turn::Done(said.map(|()| Documents {
                    statements,
                    acknowledgement,
                    left: Vec::new(),
                    more,
                    exchange: 0,
                })))
            }
        }
    }

    fn stamp(&self, value: &mut Documents, exchanges: u64) {
        value.exchange = exchanges;
    }
}

impl sealed::Sealed for ElectronicStatements {
    /// The pages before the challenge are gone in a new process.
    fn alone() -> Option<Plan<Self>> {
        None
    }
}

impl Request for ElectronicStatements {
    type Value = Documents;
}

/// `acknowledge_documents`: `None` where the bank wants no acknowledgement
/// or every statement is left at the bank.
///
/// # Errors
///
/// [`Error::Stale`] when another message went to the bank after the
/// documents arrived: the acknowledgement would refer to that one. Fetch
/// them again; the bank delivers them again.
pub(crate) fn acknowledgement(
    documents: &Documents,
    exchanges: u64,
) -> Result<Option<Start<AcknowledgeStatements>>, Error> {
    let receipts = documents.receipts();
    if receipts.is_empty() {
        return Ok(None);
    }
    if documents.exchange != exchanges {
        return Err(Error::Stale);
    }
    let acknowledgement = AcknowledgeStatements::new(receipts);
    let plan = AcknowledgeSteps { refused: false };
    Ok(Some(Start::new(Need::Open, plan, Call::Execute(acknowledgement))))
}

/// The acknowledgement: a challenge for it is cancelled (an acknowledgement
/// authorises nothing), and the call fails.
pub(crate) struct AcknowledgeSteps {
    refused: bool,
}

impl Steps<AcknowledgeStatements> for AcknowledgeSteps {
    fn answer(&mut self, reply: Reply<()>) -> Result<Turn<AcknowledgeStatements>, Error> {
        Ok(Turn::Done(reply))
    }

    fn challenge(&mut self, challenge: Challenge<AcknowledgeStatements>) -> Result<Flow<AcknowledgeStatements>, Error> {
        self.refused = true;
        Ok(Flow::Answer(challenge.cancel()))
    }

    fn failed(&mut self, error: kontofux_fints::Error) -> Result<Turn<AcknowledgeStatements>, Error> {
        if self.refused && matches!(error, kontofux_fints::Error::Cancelled) {
            let segment = SegmentId::from_static("HKQTG");
            let what = "an acknowledgement that needs strong customer authentication";
            return Err(Error::NotOffered(kontofux_fints::error::NotOffered::NotAllowed { segment, what }));
        }
        Err(error.into())
    }
}

impl sealed::Sealed for AcknowledgeStatements {
    fn alone() -> Option<Plan<Self>> {
        Some(Box::new(AcknowledgeSteps { refused: false }))
    }
}

impl Request for AcknowledgeStatements {
    type Value = ();
}
