//! Values every handler writes the same way.

use kontofux_fints::types::{Amount, Bic, Decimal, Iban, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::element::{An, Bytes, Num};
use kontofux_fints::v3::segment::group::{Btg, Kti, Ktv};
use kontofux_fints::v3::segment::parameters::SecurityClass;

use super::Cx;
use crate::bank::ledger::ExecutedOrder;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::Code;
use crate::bank::transaction::Transaction;

/// The BIC of accounts the scenario gives none.
pub(crate) const TEST_BIC: &str = "TESTDEFFXXX";

/// The three elements every parameter segment starts with (Formals D.6):
/// one order per message, one signature, security class `0`.
pub(crate) struct Head {
    pub(crate) max_orders: Num<3>,
    pub(crate) min_signatures: Num<1>,
    pub(crate) security_class: SecurityClass,
}

pub(crate) fn head() -> Result<Head, EncodeError> {
    let invalid = |_| EncodeError::Invalid { field: "parameters" };
    Ok(Head {
        max_orders: Num::new(1).map_err(invalid)?,
        min_signatures: Num::new(1).map_err(invalid)?,
        security_class: SecurityClass::None,
    })
}

/// A text the mock writes, as an element.
pub(crate) fn text<const N: usize>(value: &str) -> Result<An<N>, EncodeError> {
    An::new(value).map_err(|_| EncodeError::Invalid { field: "text" })
}

/// The national account number of a synthetic IBAN: its last ten digits.
pub(crate) fn account_number(iban: &Iban) -> &str {
    let iban = iban.as_str();
    iban.get(iban.len().saturating_sub(10)..).unwrap_or(iban)
}

/// The account of a request, in the form the request named it: `ktv` in
/// the older segment versions, `kti` in the SEPA ones (Messages B.3).
pub(crate) enum Named {
    National(Ktv),
    International(Kti),
}

impl Named {
    /// Whether the request names the account with this IBAN.
    pub(crate) fn is(&self, iban: &Iban) -> bool {
        match self {
            Self::International(kti) => match (&kti.iban, &kti.number) {
                (Some(named), _) => named == iban,
                (None, Some(number)) => iban.as_str().ends_with(number.as_str()),
                (None, None) => false,
            },
            Self::National(ktv) => iban.as_str().ends_with(ktv.number.as_str()),
        }
    }
}

/// Executes an order: the ledger records it with a new id of the form
/// `PREFIX-0001` and with what the order's Verification of Payee was.
/// Returns the id.
pub(crate) fn execute(
    cx: &mut Cx<'_>,
    transaction: Transaction,
    account: Iban,
    document: Vec<u8>,
    prefix: &str,
) -> String {
    let order_id = format!("{prefix}-{:04}", cx.ledger.executed.len() + 1);
    record(cx, transaction, account, document, &order_id);
    order_id
}

/// Executes an order on something the bank holds under `order_id` (a
/// change or a cancellation): the ledger records it under that id, with
/// what the order's Verification of Payee was.
pub(crate) fn record(cx: &mut Cx<'_>, transaction: Transaction, account: Iban, document: Vec<u8>, order_id: &str) {
    cx.ledger.executed.push(ExecutedOrder {
        transaction,
        account,
        document,
        order_id: order_id.to_owned(),
        payee_confirmed: cx.marks.payee_confirmed,
        payee_waived: cx.marks.payee_waived,
        converted: false,
        effective: None,
    });
}

/// Changes the order executed last.
pub(crate) fn amend(cx: &mut Cx<'_>, change: impl FnOnce(&mut ExecutedOrder)) {
    if let Some(last) = cx.ledger.executed.last_mut() {
        change(last);
    }
}

/// The bank declines the request: 9050 for the message, `code` for the
/// segment (Formals B.7.5).
pub(crate) fn refuse(cx: &mut Cx<'_>, code: u16, text: &str) {
    cx.answer.message(9050, "Die Nachricht enthält Fehler.");
    cx.answer.segment(cx.reference, code, text);
}

/// The scenario's account `iban` as `kti`, with its BIC or the test BIC.
pub(crate) fn kti(scenario: &Scenario, iban: &Iban) -> Result<Kti, EncodeError> {
    let bic = scenario.accounts.iter().find(|account| &account.iban == iban).and_then(|account| account.bic.clone());
    let bic = match bic {
        Some(bic) => bic,
        None => Bic::parse(TEST_BIC).map_err(|_| EncodeError::Invalid { field: "bic" })?,
    };
    Ok(Kti { iban: Some(iban.clone()), bic: Some(bic), number: None, subaccount: None, bank: None })
}

/// Bytes as a binary element.
pub(crate) fn binary(bytes: &[u8]) -> Result<Bytes, EncodeError> {
    Bytes::new(bytes.to_vec()).map_err(|_| EncodeError::Invalid { field: "binary" })
}

/// The amount without its sign.
pub(crate) fn btg(amount: &Amount) -> Result<Btg, EncodeError> {
    let value = Decimal::new(amount.value.mantissa().saturating_abs(), amount.value.scale())
        .map_err(|_| EncodeError::Invalid { field: "amount" })?;
    Ok(Btg { value, currency: amount.currency })
}

/// A number as an element.
pub(crate) fn num<const N: usize>(value: u64) -> Result<Num<N>, EncodeError> {
    Num::new(value).map_err(|_| EncodeError::Invalid { field: "number" })
}

/// The touchdown points of [`entries_page`]: the index of the next entry.
const ENTRY_PREFIX: &str = "TESTKIT-ENTRY-";

/// The index of the first entry of a page: 0 without a touchdown point, the
/// one it names otherwise; `None` for one the bank did not issue.
fn first_entry(touchdown: Option<&Touchdown>) -> Option<usize> {
    match touchdown {
        None => Some(0),
        Some(touchdown) => touchdown.as_str().strip_prefix(ENTRY_PREFIX)?.parse().ok().filter(|first| *first > 0),
    }
}

/// The page a request with this touchdown point asks for, for a listing of
/// one entry per page ([`super::Handler::page`]): 0 for a point the bank
/// did not issue.
pub(crate) fn list_page(touchdown: Option<&Touchdown>) -> u32 {
    first_entry(touchdown).and_then(|first| u32::try_from(first).ok()).map_or(0, |first| first.saturating_add(1))
}

/// The entries of `transaction` that one answer lists, cut as the scenario
/// says ([`Scenario::entries_per_page`]), with the codes that go with them:
/// 0020 with the last page, 3040 with the touchdown point of the next one,
/// 3010 where there are none, 9210 for a point the bank did not issue.
pub(crate) fn entries_page<T: Clone>(
    cx: &mut Cx<'_>,
    transaction: Transaction,
    entries: &[T],
    touchdown: Option<&Touchdown>,
) -> Vec<T> {
    let Some(start) = first_entry(touchdown).filter(|start| *start == 0 || *start < entries.len()) else {
        refuse(cx, 9210, "Aufsetzpunkt ungültig.");
        return Vec::new();
    };
    if entries.is_empty() {
        cx.answer.segment(cx.reference, 3010, "Es liegen keine Einträge vor.");
        return Vec::new();
    }
    let size = cx.scenario.page_size(transaction).unwrap_or(entries.len()).max(1);
    let end = start.saturating_add(size).min(entries.len());
    if end < entries.len() {
        let more = Code::new(3040, "Es liegen weitere Informationen vor.");
        cx.answer.segment_code(cx.reference, more.parameters([format!("{ENTRY_PREFIX}{end}")]));
    } else {
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
    }
    entries.get(start..end).unwrap_or_default().to_vec()
}
