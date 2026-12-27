//! The upper level: one `Ntry` as an [`Entry`] with its batch and its
//! transactions ([DK 7.1.6], [DK 7.4], [DK 7.5]).

use super::details::{self, Booking};
use super::values::{self, ENTRY, ENTRY_DETAILS, text};
use super::{Context, Kind, Unstated};
use super::{amounts, raw};
use crate::diag::{DiagnosticKind, Recorder, Unreadable};
use crate::model::{Batch, Entry, EntryStatus, MoreEntry, TransactionDetails, boxed};
use crate::types::{Amount, Decimal};
use crate::xml::{Node, report_unknown};

/// Reads one `Ntry`. An entry without a readable amount and indicator
/// cannot be read: the statement records it ([`Unreadable`]).
pub(super) fn entry(node: &Node, context: &Context<'_>, recorder: &mut Recorder) -> Result<Entry, Unreadable> {
    report_unknown(node, ENTRY, "Ntry", recorder);
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit);
    let amount = node.child("Amt").and_then(values::amount).zip(debit);
    let Some((amount, debit)) = amount.and_then(|(amount, debit)| Some((values::signed(amount, debit)?, debit))) else {
        let mut unreadable = recorder.unreadable(DiagnosticKind::InvalidAmount, Some(node.line), "Ntry/Amt");
        let max = recorder.max_text_len();
        unreadable.add_content(&raw::xml(node, max), max);
        return Err(unreadable);
    };
    let mut code = values::transaction_code(node.child("BkTxCd"));
    code.booking_text = node.value_at(&["AddtlNtryInf"]).map(str::to_owned);
    let booking = Booking { debit, reversal: reversal(node), returned: code.is_return(), account: context.account };
    let entry_details: Vec<&Node> = node.children("NtryDtls").collect();
    for details in &entry_details {
        report_unknown(details, ENTRY_DETAILS, "Ntry/NtryDtls", recorder);
    }
    let batch = entry_details.iter().find_map(|details| details.child("Btch")).map(|batch| self::batch(batch, booking));
    let mut transactions: Vec<TransactionDetails> = entry_details
        .iter()
        .flat_map(|details| details.children("TxDtls"))
        .map(|transaction| details::details(transaction, booking, recorder))
        .collect();
    settle(&mut transactions, amount);
    check(amount, &transactions, batch.as_ref(), node.line, recorder);
    Ok(Entry {
        status: status(node, context.kind, recorder),
        booking_date: date(node, "BookgDt", recorder),
        value_date: date(node, "ValDt", recorder),
        amount,
        reversal: booking.reversal,
        reference: node.value_at(&["NtryRef"]).map(str::to_owned),
        bank_reference: node.value_at(&["AcctSvcrRef"]).map(str::to_owned),
        code,
        batch,
        statement_date: None,
        transactions,
        more: boxed(more(node, recorder)),
    })
}

/// What few banks say about the entry as a whole ([DK 7.1.6]).
fn more(node: &Node, recorder: &mut Recorder) -> MoreEntry {
    let (charges, charge_records) = amounts::charges(node, "Ntry", recorder);
    let (interest_total, interest) = amounts::interest(node, "Ntry", recorder);
    MoreEntry {
        // A date that is not one is reported with the booking date.
        booked_at: node.at(&["BookgDt", "DtTm"]).and_then(values::date_time),
        amounts: amounts::amount_details(node, "Ntry", recorder).map(Box::new),
        charges,
        charge_records,
        interest,
        interest_total,
        card: details::card(node, "Ntry", recorder),
        details_message_id: text(node, &["AddtlInfInd", "MsgId"]),
    }
}

/// The status the bank states, in the place of either version. Blank is
/// none; a term of the bank's own (`Prtry`) is one the reader does not know,
/// whatever it says.
fn stated(node: &Node) -> Result<EntryStatus, Unstated> {
    match node.value_at_any(&[&["Sts", "Cd"], &["Sts"]]) {
        Some("BOOK") => Ok(EntryStatus::Booked),
        Some("PDNG") => Ok(EntryStatus::Pending),
        Some("INFO") => Ok(EntryStatus::Information),
        Some("FUTR") => Ok(EntryStatus::Future),
        Some(_) => Err(Unstated::Unknown),
        None if node.value_at(&["Sts", "Prtry"]).is_some() => Err(Unstated::Unknown),
        None => Err(Unstated::Missing),
    }
}

/// Why [`status`] is the reader's and not the bank's word, where it is: for
/// a caller that knows more about the document (`bridge::Slot`).
pub(super) fn unstated(node: &Node) -> Option<Unstated> {
    stated(node).err()
}

/// `RvslInd`: `true` (or `1`, the other spelling of an XML boolean).
fn reversal(node: &Node) -> bool {
    matches!(node.value_at(&["RvslInd"]), Some("true" | "1"))
}

/// `Sts` (version 02) or `Sts/Cd` (version 08): `BOOK`, `PDNG`, `INFO`
/// and `FUTR` ([DK 7.2.6]). An unknown status, also one of the bank's own
/// (`Sts/Prtry`), is reported and the entry
/// taken for information only: it is not known to be on the account. A
/// missing one is reported as well; in a camt.053, which "contains booked
/// transactions only" ([DK 7.2]), the entry is booked, in a camt.052 or
/// camt.054, which carry pending entries too ([DK 7.3.3]), it is for
/// information.
fn status(node: &Node, kind: Kind, recorder: &mut Recorder) -> EntryStatus {
    match stated(node) {
        Ok(status) => status,
        Err(Unstated::Unknown) => {
            recorder.report(DiagnosticKind::UnknownCode, Some(node.line), "Ntry/Sts");
            EntryStatus::Information
        }
        Err(Unstated::Missing) => {
            recorder.report(DiagnosticKind::MissingField, Some(node.line), "Ntry/Sts");
            match kind {
                Kind::Statement => EntryStatus::Booked,
                Kind::Report | Kind::Notification => EntryStatus::Information,
            }
        }
    }
}

/// A date element of the entry; reported where present and not a day.
fn date(node: &Node, name: &str, recorder: &mut Recorder) -> Option<crate::types::Date> {
    let element = node.child(name)?;
    let date = values::date_choice(element);
    if date.is_none() {
        recorder.report(DiagnosticKind::InvalidDate, Some(element.line), format!("Ntry/{name}"));
    }
    date
}

/// `NtryDtls/Btch` ([DK 7.4] case C): the total signed by its own
/// indicator, or else by the entry's.
fn batch(node: &Node, booking: Booking<'_>) -> Batch {
    let debit = node.value_at(&["CdtDbtInd"]).and_then(values::debit).unwrap_or(booking.debit);
    Batch {
        message_id: node.value_at(&["MsgId"]).map(str::to_owned),
        payment_information_id: node.value_at(&["PmtInfId"]).map(str::to_owned),
        number_of_transactions: node.value_at(&["NbOfTxs"]).and_then(|count| count.parse().ok()),
        total: node.child("TtlAmt").and_then(values::amount).and_then(|total| values::signed(total, debit)),
    }
}

/// The transactions of a version-02 batch have no amount in the account's
/// currency (`TxDtls/Amt` is new in version 08), only the settlement amount
/// `AmtDtls/TxAmt`. Where every transaction has one in the currency of the
/// entry and they add up to the amount booked, they are the amounts
/// booked, and become the transactions' amounts; otherwise the amounts
/// stay absent rather than show a value in another currency or before
/// charges.
fn settle(transactions: &mut [TransactionDetails], booked: Amount) {
    if transactions.len() < 2 || transactions.iter().any(|transaction| transaction.amount.is_some()) {
        return;
    }
    let negative = booked.value.is_negative();
    let signed: Option<Vec<Amount>> = transactions
        .iter()
        .map(|transaction| {
            let amount = transaction.settlement_amount.filter(|amount| amount.currency == booked.currency)?;
            values::signed(amount, negative)
        })
        .collect();
    let Some(signed) = signed else { return };
    if sum(signed.iter().copied()) == Some(booked.value) {
        for (transaction, amount) in transactions.iter_mut().zip(signed) {
            transaction.amount = Some(amount);
        }
    }
}

/// The sum rule of [DK 7.1.7] ("`<Amt>` = sum of all
/// `<NtryDtls><TxDtls><Amt>` of this entry") and the number of
/// transactions of a batch ([DK 7.4]): reported as
/// [`DiagnosticKind::Inconsistent`] where the document says otherwise.
fn check(
    booked: Amount,
    transactions: &[TransactionDetails],
    batch: Option<&Batch>,
    line: u32,
    recorder: &mut Recorder,
) {
    let amounts: Option<Vec<Amount>> = transactions.iter().map(|transaction| transaction.amount).collect();
    if let Some(amounts) = amounts.filter(|amounts| !amounts.is_empty()) {
        let same_currency = amounts.iter().all(|amount| amount.currency == booked.currency);
        if same_currency && sum(amounts.into_iter()) != Some(booked.value) {
            recorder.report(DiagnosticKind::Inconsistent, Some(line), "Ntry/NtryDtls/TxDtls/Amt");
        }
    }
    let itemised = transactions.len();
    let stated = batch.and_then(Batch::number_of_transactions);
    if stated.is_some_and(|stated| itemised > 1 && usize::try_from(stated).ok() != Some(itemised)) {
        recorder.report(DiagnosticKind::Inconsistent, Some(line), "Ntry/NtryDtls/Btch/NbOfTxs");
    }
}

/// The sum of `amounts`; `None` on overflow.
fn sum(mut amounts: impl Iterator<Item = Amount>) -> Option<Decimal> {
    amounts.try_fold(Decimal::ZERO, |total, amount| total.checked_add(amount.value))
}
