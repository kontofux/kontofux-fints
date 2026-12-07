//! SEPA-Kontoverbindung anfordern, `HKSPA` [Messages C.10.1].

use kontofux_fints::types::Bic;
use kontofux_fints::v3::segment::EncodeError;
use kontofux_fints::v3::segment::business::accounts::{HispaV1, HispaV2, HispaV3, HispasV3, SepaAccountParametersV3};
use kontofux_fints::v3::segment::element::Num;
use kontofux_fints::v3::segment::group::Ktz;
use kontofux_fints::v3::wire::RawSegment;

use super::common::{TEST_BIC, account_number, head, text};
use super::{Cx, Handler};
use crate::bank::scenario::Scenario;
use crate::bank::server::parameters::kik;
use crate::bank::server::reply::{Deferred, deferred};
use crate::bank::transaction::Transaction;

pub(crate) struct Accounts;

impl Handler for Accounts {
    fn transaction(&self) -> Transaction {
        Transaction::Accounts
    }

    /// `HISPAS` 3 with the SEPA schemas and the "Nationale Kontoverbindung
    /// erlaubt" of the scenario [Messages C.10.1.5].
    fn parameters(&self, scenario: &Scenario, reference: u16) -> Result<Vec<Deferred>, EncodeError> {
        let head = head()?;
        let parameters = SepaAccountParametersV3 {
            single_accounts: true,
            national_accounts: scenario.national_accounts,
            structured_purpose: false,
            max_entries_allowed: false,
            reserved_purpose_len: Num::ZERO,
            formats: scenario.sepa_descriptors.clone(),
        };
        let hispas = HispasV3 {
            max_orders: head.max_orders,
            min_signatures: head.min_signatures,
            security_class: head.security_class,
            parameters,
        };
        Ok(vec![deferred(hispas, Some(reference))])
    }

    /// `HISPA` in the version of the request, one `ktz` per account.
    fn handle(&self, cx: &mut Cx<'_>, request: &RawSegment<'_, '_>) -> Result<(), EncodeError> {
        let accounts = cx.scenario.accounts.iter().map(|account| {
            let sepa = account.sepa;
            let bic = match &account.bic {
                Some(bic) => bic.clone(),
                None => Bic::parse(TEST_BIC).map_err(|_| EncodeError::Invalid { field: "bic" })?,
            };
            Ok(Ktz {
                sepa,
                iban: sepa.then(|| account.iban.clone()),
                bic: sepa.then_some(bic),
                number: text(account_number(&account.iban))?,
                subaccount: None,
                bank: kik(&cx.scenario.bank)?,
            })
        });
        let accounts = accounts.collect::<Result<Vec<_>, EncodeError>>()?;
        cx.answer.segment(cx.reference, 20, "Auftrag ausgeführt.");
        let at = Some(cx.reference);
        cx.answer.data(match request.head().version {
            1 => deferred(HispaV1 { accounts }, at),
            2 => deferred(HispaV2 { accounts }, at),
            _ => deferred(HispaV3 { accounts }, at),
        });
        Ok(())
    }
}
