//! What a [`Statement`] sends: `HKKAZ` [Messages C.2.1.1.1] or `HKCAZ`
//! [Messages C.2.3.1.1.1], chosen from what the bank offers, the user
//! parameter data permit and the application can read.

use super::{Statement, StatementFormat};
use crate::dialog::plan::{Plan, PlanCx};
use crate::error::{Error, NotOffered};
use crate::op::address::{kti, ktv, national};
use crate::op::schemas::same_message;
use crate::types::SepaDescriptor;
use crate::v3::segment::Segment;
use crate::v3::segment::business::camt::{CamtMessages, HicazsV1, Hkcaz, HkcazV1};
use crate::v3::segment::business::statement::{Hkkaz, HkkazV5, HkkazV6, HkkazV7};

/// "Unterstützte camt-messages" holds at most 99 formats [Messages D].
const MAX_CAMT_MESSAGES: usize = 99;

/// The request a statement becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    /// `HKKAZ` in this version.
    Mt940(u16),
    /// `HKCAZ` naming these camt versions, in the bank's spelling.
    Camt(Vec<SepaDescriptor>),
}

/// The plan of `statement`: one `HKKAZ` or `HKCAZ` for the one account,
/// "Alle Konten" `N` (always allowed; `J` would need "Alle Konten erlaubt"
/// in the BPD [Messages D]), no "Maximale Anzahl Einträge" (the bank cuts
/// the response where it wants [Formals B.6.3]) and the touchdown point of
/// the page before, if any.
pub(super) fn plan(statement: &Statement, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    crate::op::check_period(statement.from, statement.to)?;
    match choose(statement, cx)? {
        Request::Mt940(version) => mt940(statement, version, cx),
        Request::Camt(formats) => camt(statement, formats, cx),
    }
}

/// The format to ask in: the preferred one where it can be used, the other
/// one otherwise (camt without a preference). camt is a candidate only if
/// the application named the versions it reads. If neither can be used,
/// the reason the preferred one cannot.
fn choose(statement: &Statement, cx: &PlanCx<'_>) -> Result<Request, Error> {
    let camt = || camt_formats(statement, cx).map(Request::Camt);
    let mt940 = || mt940_version(statement, cx).map(Request::Mt940);
    if statement.camt.is_empty() {
        return mt940();
    }
    match statement.format {
        Some(StatementFormat::Mt940) => mt940().or_else(|error| camt().map_err(|_| error)),
        _ => camt().or_else(|error| mt940().map_err(|_| error)),
    }
}

/// The version of `HKKAZ` to send, if the bank offers it and the UPD
/// permit it for the account.
fn mt940_version(statement: &Statement, cx: &PlanCx<'_>) -> Result<u16, Error> {
    let version = cx.version::<Hkkaz>()?;
    cx.permitted(&statement.account, HkkazV7::ID)?;
    Ok(version)
}

/// The camt version to name in `HKCAZ`, if the bank offers it, the UPD
/// permit it and the bank lists one of the versions the application named
/// ("gemäß BPD zugelassene Formate" [Messages C.2.3.1.1.1]): exactly one,
/// the first the application named (its preference) that the bank lists.
/// The element may repeat, but banks, the Sparkassen among them, fail when
/// more than one version is named (hbci4java's experience).
fn camt_formats(statement: &Statement, cx: &PlanCx<'_>) -> Result<Vec<SepaDescriptor>, Error> {
    cx.version::<Hkcaz>()?;
    cx.permitted(&statement.account, HkcazV1::ID)?;
    let offered = cx
        .state()
        .bank()
        .and_then(|bank| bank.catalog().parameters::<HicazsV1>().ok().flatten())
        .map(|hicazs| hicazs.parameters.formats)
        .unwrap_or_default();
    let mut formats = common_formats(&statement.camt, &offered);
    formats.truncate(1);
    if formats.is_empty() {
        return Err(Error::NotOffered(NotOffered::NotAllowed {
            segment: HkcazV1::ID,
            what: "none of the camt versions the application reads",
        }));
    }
    Ok(formats)
}

/// The versions of `named` (best first) that the bank `offered`, in the
/// bank's spelling, each once, at most 99.
pub(in crate::op) fn common_formats(named: &[SepaDescriptor], offered: &[SepaDescriptor]) -> Vec<SepaDescriptor> {
    let mut common: Vec<SepaDescriptor> = Vec::new();
    for wanted in named {
        let theirs = offered.iter().find(|theirs| same_message(theirs, wanted));
        if let Some(theirs) = theirs.filter(|theirs| !common.contains(theirs)) {
            common.push(theirs.clone());
        }
    }
    common.truncate(MAX_CAMT_MESSAGES);
    common
}

/// `HKKAZ`: `ktv` in versions 5 and 6, `kti` in version 7 [HBCI 2.2
/// VII.2.1.1; Messages C.2.1.1.1.1, C.2.1.1.1.2].
fn mt940(statement: &Statement, version: u16, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    let plan = Plan::new(HkkazV7::ID);
    let (from, to, touchdown) = (statement.from, statement.to, statement.touchdown.clone());
    let national = || -> Result<HkkazV6, Error> {
        let account = ktv(&national(&statement.account, cx))?;
        Ok(HkkazV6 { account, all_accounts: false, from, to, max_entries: None, touchdown: touchdown.clone() })
    };
    Ok(match version {
        5 => plan.segment(HkkazV5::from(national()?)),
        6 => plan.segment(national()?),
        _ => plan.segment(HkkazV7 {
            account: kti(&statement.account, cx)?,
            all_accounts: false,
            from,
            to,
            max_entries: None,
            touchdown,
        }),
    })
}

/// `HKCAZ` version 1 [Messages C.2.3.1.1.1].
fn camt(statement: &Statement, formats: Vec<SepaDescriptor>, cx: &PlanCx<'_>) -> Result<Plan, Error> {
    Ok(Plan::new(HkcazV1::ID).segment(HkcazV1 {
        account: kti(&statement.account, cx)?,
        formats: CamtMessages(formats),
        all_accounts: false,
        from: statement.from,
        to: statement.to,
        max_entries: None,
        touchdown: statement.touchdown.clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor(text: &str) -> SepaDescriptor {
        SepaDescriptor::new(text).unwrap()
    }

    const V08: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.08";
    const V02: &str = "urn:iso:std:iso:20022:tech:xsd:camt.052.001.02";

    #[test]
    fn the_common_formats_keep_the_applications_order_and_the_banks_spelling() {
        let named = [descriptor("camt.052.001.08"), descriptor("camt.052.001.99"), descriptor(V02)];
        let offered = [descriptor(V02), descriptor(V08)];
        assert_eq!(common_formats(&named, &offered), [descriptor(V08), descriptor(V02)]);
    }

    #[test]
    fn a_format_named_twice_is_sent_once() {
        let named = [descriptor(V08), descriptor("camt.052.001.08")];
        assert_eq!(common_formats(&named, &[descriptor(V08)]), [descriptor(V08)]);
    }

    #[test]
    fn a_period_that_ends_before_it_starts_is_refused() {
        use crate::types::{AccountRef, Date, Iban};
        use crate::v3::segment::EncodeError;
        let period = |statement: &Statement| crate::op::check_period(statement.from, statement.to);
        let date = |day| Date::new(2026, 11, day).unwrap();
        let statement = Statement::of(AccountRef::sepa(Iban::parse("DE89370400440532013000").unwrap(), None));
        assert!(period(&statement.clone().since(date(2)).until(date(2))).is_ok());
        assert!(period(&statement.clone().until(date(1))).is_ok());
        let refused = period(&statement.since(date(2)).until(date(1))).unwrap_err();
        assert!(matches!(refused, Error::Invalid(EncodeError::Invalid { field: "to" })), "{refused:?}");
    }

    #[test]
    fn no_common_format_is_none() {
        assert!(common_formats(&[descriptor(V02)], &[descriptor(V08)]).is_empty());
        assert!(common_formats(&[], &[descriptor(V08)]).is_empty());
    }
}
