//! The user's trusted payees: list (`HKPWB`), add (`HKPWE`), change
//! (`HKPWA`), remove (`HKPWL`) [Messages C.11.4]. The bank keeps what the
//! orders did while it runs.

use kontofux_fints::types::{Bic, Iban, Touchdown};
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::trusted::{
    ChangeEntryParameters, DeleteEntryParameters, HipwasV1, HipwasV2, HipwbV1, HipwbV2, HipwbsV1, HipwbsV2, HipweV1,
    HipweV2, HipwesV1, HipwesV2, HipwlsV1, HkpwaV1, HkpwaV2, HkpwbV1, HkpwbV2, HkpweV1, HkpweV2, HkpwlV1,
    ListEntriesParameters, OwnAccountParameters, TrustedAccount,
};
use kontofux_fints::v3::segment::element::An;
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{Head, Named, TEST_BIC, entries_page, execute, head, list_page, record, refuse, text};
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::server::request::decode;
use crate::bank::transaction::Transaction;
use crate::bank::trusted::MockTrustedPayee;

/// Whether the request names one of the user's accounts exactly where it has
/// to: refused with 9210 otherwise. Version 1 may name one in any case.
fn account_fits(cx: &mut Cx<'_>, account: Option<Kti>, version: u16) -> bool {
    let needed = cx.scenario.trust.needs_account;
    let fits = match account {
        None => !needed,
        Some(_) if !needed && version > 1 => false,
        Some(kti) => {
            let named = Named::International(kti);
            cx.scenario.accounts.iter().any(|own| named.is(&own.iban))
        }
    };
    if !fits {
        refuse(cx, 9210, "Keine gültige Kontonummer des Kunden.");
    }
    fits
}

/// The ledger's account of an order that belongs to the user: the first.
fn user_account(cx: &Cx<'_>) -> Option<Iban> {
    cx.scenario.accounts.first().map(|account| account.iban.clone())
}

/// What an order said, as the ledger's document.
fn written(entry_name: Option<&An<70>>, name: Option<&An<70>>, account: Option<&TrustedAccount>) -> Vec<u8> {
    let part = |text: Option<&An<70>>| text.map(|text| text.as_str().to_owned()).unwrap_or_default();
    let iban = account.map(|account| account.iban.as_str()).unwrap_or_default();
    format!("{}|{}|{iban}", part(entry_name), part(name)).into_bytes()
}

fn unknown_entry(cx: &mut Cx<'_>) {
    refuse(cx, 9160, "Technische Kennung existiert nicht.");
}

/// `HKPWB`.
pub(crate) struct List;

impl Handler for List {
    fn transaction(&self) -> Transaction {
        Transaction::TrustedPayees
    }

    /// `HIPWBS` in the scenario's versions (default 2).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let parameters =
            ListEntriesParameters { own_account_required: scenario.trust.needs_account, max_entries_allowed: false };
        let versions = scenario.versions_of(Transaction::TrustedPayees, &[1, 2]);
        versions
            .into_iter()
            .map(|version| {
                let Head { max_orders, min_signatures, security_class } = head()?;
                Ok(match version {
                    1 => deferred(HipwbsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference)),
                    _ => deferred(HipwbsV2 { max_orders, min_signatures, security_class, parameters }, Some(reference)),
                })
            })
            .collect()
    }

    fn page(&self, request: &RawSegment<'_, '_>) -> u32 {
        list_request(request).map_or(1, |(_, touchdown)| list_page(touchdown.as_ref()))
    }

    /// One `HIPWB` per entry, in the version of the request.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Some((account, touchdown)) = list_request(request) else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        // Both versions may name an account where none is needed.
        if !account_fits(cx, account, 1) {
            return Ok(());
        }
        let entries = cx.trusted.clone();
        let test_bic = Bic::parse(TEST_BIC).map_err(|_| EncodeError::Invalid { field: "bic" })?;
        for entry in entries_page(cx, Transaction::TrustedPayees, &entries, touchdown.as_ref()) {
            let id = text(&entry.id)?;
            let entry_name = entry.entry_name.as_deref().map(text).transpose()?;
            let payee_name = entry.name.as_deref().map(text).transpose()?;
            let bic = entry.bic.clone().unwrap_or_else(|| test_bic.clone());
            let kti = |iban| Kti { iban: Some(iban), bic: Some(bic), number: None, subaccount: None, bank: None };
            let payee_account = entry.iban.clone().map(kti);
            cx.answer.data(match request.head().version {
                1 => deferred(HipwbV1 { id, entry_name, payee_name, payee_account }, Some(cx.reference)),
                _ => deferred(HipwbV2 { id, entry_name, payee_name, payee_account }, Some(cx.reference)),
            });
        }
        Ok(())
    }
}

fn list_request(request: &RawSegment<'_, '_>) -> Option<(Option<Kti>, Option<Touchdown>)> {
    match request.head().version {
        1 => decode::<HkpwbV1>(*request).ok().map(|hkpwb| (hkpwb.account, hkpwb.touchdown)),
        _ => decode::<HkpwbV2>(*request).ok().map(|hkpwb| (hkpwb.account, hkpwb.touchdown)),
    }
}

/// `HKPWE`.
pub(crate) struct Add;

impl Handler for Add {
    fn transaction(&self) -> Transaction {
        Transaction::AddTrustedPayee
    }

    /// `HIPWES` in the scenario's versions (default 2).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let parameters = OwnAccountParameters { own_account_required: Some(scenario.trust.needs_account) };
        let versions = scenario.versions_of(Transaction::AddTrustedPayee, &[1, 2]);
        versions
            .into_iter()
            .map(|version| {
                let Head { max_orders, min_signatures, security_class } = head()?;
                Ok(match version {
                    1 => deferred(HipwesV1 { max_orders, min_signatures, security_class, parameters }, Some(reference)),
                    _ => deferred(HipwesV2 { max_orders, min_signatures, security_class, parameters }, Some(reference)),
                })
            })
            .collect()
    }

    /// Adds the entry and answers with its new id.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        let order = match version {
            1 => decode::<HkpweV1>(*request).ok().map(|o| (o.account, o.entry_name, o.payee_name, o.payee_account)),
            _ => decode::<HkpweV2>(*request).ok().map(|o| (o.account, o.entry_name, o.payee_name, o.payee_account)),
        };
        let Some((account, entry_name, payee_name, payee)) = order else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if !account_fits(cx, account, version) {
            return Ok(());
        }
        let Some(own) = user_account(cx) else { return Ok(()) };
        let document = written(Some(&entry_name), Some(&payee_name), Some(&payee));
        let id = execute(cx, Transaction::AddTrustedPayee, own, document, "TRUST");
        cx.trusted.push(MockTrustedPayee {
            id: id.clone(),
            entry_name: Some(entry_name.as_str().to_owned()),
            name: Some(payee_name.as_str().to_owned()),
            bic: payee.bic.clone(),
            iban: Some(payee.iban),
        });
        let id = Some(text(&id)?);
        cx.answer.data(match version {
            1 => deferred(HipweV1 { id }, Some(cx.reference)),
            _ => deferred(HipweV2 { id }, Some(cx.reference)),
        });
        cx.answer.segment(cx.reference, 10, "Auftrag entgegengenommen.");
        Ok(())
    }
}

/// `HKPWA`.
pub(crate) struct Change;

impl Handler for Change {
    fn transaction(&self) -> Transaction {
        Transaction::ChangeTrustedPayee
    }

    /// `HIPWAS` in the scenario's versions (default 2).
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let own_account_required = scenario.trust.needs_account;
        let (entry_name_changeable, payee_name_changeable, account_changeable) = scenario.trust.changeable;
        let versions = scenario.versions_of(Transaction::ChangeTrustedPayee, &[1, 2]);
        versions
            .into_iter()
            .map(|version| {
                let Head { max_orders, min_signatures, security_class } = head()?;
                Ok(match version {
                    1 => {
                        let parameters = OwnAccountParameters { own_account_required: Some(own_account_required) };
                        deferred(HipwasV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))
                    }
                    _ => {
                        let parameters = ChangeEntryParameters {
                            own_account_required,
                            entry_name_changeable,
                            payee_name_changeable,
                            account_changeable,
                        };
                        deferred(HipwasV2 { max_orders, min_signatures, security_class, parameters }, Some(reference))
                    }
                })
            })
            .collect()
    }

    /// Overwrites what the entry says with what the order names; version 2
    /// must name exactly what can be changed.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let version = request.head().version;
        let order = match version {
            1 => decode::<HkpwaV1>(*request)
                .ok()
                .map(|o| (o.account, o.id, (o.entry_name, o.payee_name, o.payee_account))),
            _ => decode::<HkpwaV2>(*request)
                .ok()
                .map(|o| (o.account, o.id, (o.entry_name, o.payee_name, o.payee_account))),
        };
        let Some((account, id, (entry_name, payee_name, payee))) = order else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if !account_fits(cx, account, version) {
            return Ok(());
        }
        let named = (entry_name.is_some(), payee_name.is_some(), payee.is_some());
        if version > 1 && named != cx.scenario.trust.changeable {
            refuse(cx, 9160, "Angaben zum Whitelist-Eintrag nicht zulässig.");
            return Ok(());
        }
        let Some(entry) = cx.trusted.iter_mut().find(|entry| entry.id == id.as_str()) else {
            unknown_entry(cx);
            return Ok(());
        };
        if let Some(entry_name) = &entry_name {
            entry.entry_name = Some(entry_name.as_str().to_owned());
        }
        if let Some(payee_name) = &payee_name {
            entry.name = Some(payee_name.as_str().to_owned());
        }
        if let Some(payee) = &payee {
            (entry.iban, entry.bic) = (Some(payee.iban.clone()), payee.bic.clone());
        }
        let document = written(entry_name.as_ref(), payee_name.as_ref(), payee.as_ref());
        if let Some(own) = user_account(cx) {
            record(cx, Transaction::ChangeTrustedPayee, own, document, id.as_str());
        }
        cx.answer.segment(cx.reference, 20, "Whitelist-Eintrag wurde geändert.");
        Ok(())
    }
}

/// `HKPWL`.
pub(crate) struct Remove;

impl Handler for Remove {
    fn transaction(&self) -> Transaction {
        Transaction::RemoveTrustedPayee
    }

    /// `HIPWLS` 1.
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let Head { max_orders, min_signatures, security_class } = head()?;
        let parameters = DeleteEntryParameters {
            own_account_required: scenario.trust.needs_account,
            entry_data_required: scenario.trust.needs_data,
            delete_all_allowed: scenario.trust.all_deletable,
        };
        Ok(vec![deferred(HipwlsV1 { max_orders, min_signatures, security_class, parameters }, Some(reference))])
    }

    /// Removes the entry, or all with "Alle Einträge" = J, checking the
    /// conditions of the standard.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let Ok(HkpwlV1 { account, id, entry_name, payee_name, payee_account, all_entries }) =
            decode::<HkpwlV1>(*request)
        else {
            refuse(cx, 9010, "Auftrag abgelehnt.");
            return Ok(());
        };
        if !account_fits(cx, account, 1) {
            return Ok(());
        }
        let trust = &cx.scenario.trust;
        let complete = entry_name.is_some() && payee_name.is_some() && payee_account.is_some();
        let all_expected = trust.all_deletable && !trust.needs_data;
        if (trust.needs_data && !complete) || all_entries.is_some() != all_expected {
            refuse(cx, 9160, "Angaben zum Whitelist-Eintrag fehlen oder sind nicht zulässig.");
            return Ok(());
        }
        let fits = |entry: &MockTrustedPayee| {
            let is = |text: &Option<An<70>>, held: &Option<String>| {
                text.as_ref().is_none_or(|text| held.as_deref() == Some(text.as_str()))
            };
            entry.id == id.as_str()
                && is(&entry_name, &entry.entry_name)
                && is(&payee_name, &entry.name)
                && payee_account.as_ref().is_none_or(|payee| entry.iban.as_ref() == Some(&payee.iban))
        };
        if all_entries == Some(true) {
            cx.trusted.clear();
        } else {
            let Some(index) = cx.trusted.iter().position(fits) else {
                unknown_entry(cx);
                return Ok(());
            };
            cx.trusted.remove(index);
        }
        if let Some(own) = user_account(cx) {
            record(cx, Transaction::RemoveTrustedPayee, own, Vec::new(), id.as_str());
        }
        cx.answer.segment(cx.reference, 20, "Whitelist-Eintrag wurde gelöscht.");
        Ok(())
    }
}
