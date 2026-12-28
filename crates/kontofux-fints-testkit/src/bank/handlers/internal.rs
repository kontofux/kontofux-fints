//! SEPA-Übertrag [Messages C.10.2.8.2]: the accounts the bank accepts as
//! recipients (`HKCUB`, `HICUB`) and the transfer to one of them (`HKCUM`).

use kontofux_fints::types::Bic;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::internal::{
    HicubV1, HicubsV1, HicumsV1, HkcubV1, HkcumV1, InternalTransferParameters, RecipientDetails,
    RecipientListParameters,
};
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, TEST_BIC, entries_page, execute, head, kti, list_page, refuse, text};
use super::transfer::debtor;
use super::{Cx, Handler};
use crate::bank::internal::MockRecipientAccount;
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Code, Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;

/// `HKCUB`.
pub(crate) struct Recipients;

impl Handler for Recipients {
    fn transaction(&self) -> Transaction {
        Transaction::RecipientAccounts
    }

    /// `HICUBS` 1: no limit may be given.
    fn parameters(&self, _scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = RecipientListParameters { max_entries_allowed: false };
        Ok(vec![deferred(HicubsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        decode::<HkcubV1>(*request).map_or(1, |hkcub| list_page(hkcub.touchdown.as_ref()))
    }

    /// One `HICUB` with the recipients of the account; 3010 if there are
    /// none.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let hkcub = match decode::<HkcubV1>(*request) {
            Ok(hkcub) if hkcub.max_entries.is_none() => hkcub,
            _ => {
                refuse(cx, 9010, "Auftrag abgelehnt.");
                return Ok(());
            }
        };
        let Some(account) = debtor(cx.scenario, &hkcub.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let kept: Vec<&MockRecipientAccount> =
            cx.scenario.recipients.iter().filter(|recipient| recipient.from == account).collect();
        let listed = entries_page(cx, Transaction::RecipientAccounts, &kept, hkcub.touchdown.as_ref());
        if !listed.is_empty() {
            let recipients = listed.iter().map(|recipient| details(recipient)).collect::<Result<_, _>>()?;
            let hicub = HicubV1 { account: kti(cx.scenario, &account)?, recipients };
            cx.answer.data(deferred(hicub, Some(cx.reference)));
        }
        Ok(())
    }
}

/// A recipient as `HICUB` describes it.
fn details(recipient: &MockRecipientAccount) -> Result<RecipientDetails, EncodeError> {
    let bic = match &recipient.bic {
        Some(bic) => bic.clone(),
        None => Bic::parse(TEST_BIC).map_err(|_| EncodeError::Invalid { field: "bic" })?,
    };
    Ok(RecipientDetails {
        account: Kti { iban: Some(recipient.iban.clone()), bic: Some(bic), number: None, subaccount: None, bank: None },
        name: recipient.name.as_deref().map(text).transpose()?,
        name_2: recipient.name_2.as_deref().map(text).transpose()?,
        account_kind: None,
        product_name: recipient.product_name.as_deref().map(text).transpose()?,
    })
}

/// `HKCUM`.
pub(crate) struct Transfer;

impl Handler for Transfer {
    fn transaction(&self) -> Transaction {
        Transaction::InternalTransfer
    }

    /// `HICUMS` 1: a few purpose codes; the schemas of its own the scenario
    /// gives ([`Scenario::transaction_formats`]), else those of `HISPAS`.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = InternalTransferParameters {
            purpose_codes: Some(text("CASH;INTC")?),
            formats: scenario.formats_of(Transaction::InternalTransfer),
        };
        Ok(vec![deferred(HicumsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    /// Executes the transfer if the document's creditor (IBAN, and BIC if it
    /// names one) is one of the recipients the bank keeps for the account
    /// and it names no execution date; 0010 and 3070 as for a single transfer.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(hkcum) = decode::<HkcumV1>(*request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        let Some(account) = debtor(cx.scenario, &hkcum.account) else {
            refuse(cx, 9210, "Keine gültige Kontoverbindung des Kunden.");
            return Ok(());
        };
        let document = hkcum.document.into_bytes();
        let xml = String::from_utf8_lossy(&document).into_owned();
        let creditor = between(&xml, "<CdtrAcct>", "</CdtrAcct>").and_then(|text| between(text, "<IBAN>", "</IBAN>"));
        let named = |recipient: &&MockRecipientAccount| {
            recipient.from == account && creditor.is_some_and(|creditor| creditor == recipient.iban.as_str())
        };
        let Some(recipient) = cx.scenario.recipients.iter().find(named) else {
            refuse(cx, 9210, "Empfänger-IBAN ist kein Empfängerkonto.");
            return Ok(());
        };
        // A document may leave the BIC out; one it names is the kept one.
        let agent = between(&xml, "<CdtrAgt>", "</CdtrAgt>")
            .and_then(|text| between(text, "<BICFI>", "</BICFI>").or_else(|| between(text, "<BIC>", "</BIC>")));
        let office = |bic: &str| bic.strip_suffix("XXX").unwrap_or(bic).to_owned();
        let kept = recipient.bic.as_ref().map_or(TEST_BIC, Bic::as_str);
        if agent.is_some_and(|agent| office(agent) != office(kept)) {
            refuse(cx, 9210, "BIC gehört nicht zum Empfängerkonto.");
            return Ok(());
        }
        if between(&xml, "<ReqdExctnDt>", "</ReqdExctnDt>").is_some_and(|date| !date.contains("1999-01-01")) {
            refuse(cx, 9150, "Ausführungsdatum darf nicht belegt werden.");
            return Ok(());
        }
        let order_id = execute(cx, Transaction::InternalTransfer, account, document, "INTERNAL");
        cx.answer.segment(cx.reference, 10, "Auftrag zur Ausführung vorgemerkt.");
        cx.answer.segment_code(
            cx.reference,
            Code::new(3070, "Auftrag wird unter Referenz verarbeitet.").parameters(vec![order_id]),
        );
        Ok(())
    }
}

/// The text between the first `start` and the next `end`.
fn between<'t>(text: &'t str, start: &str, end: &str) -> Option<&'t str> {
    text.split_once(start)?.1.split_once(end).map(|(inner, _)| inner)
}
