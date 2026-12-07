//! Read transactions [Messages C.10.1.3, C.2.1.2, C.2.1.1.1, C.2.3.1.1]:
//! the accounts after the login, the balance and the statement in two pages
//! [Formals B.6.3]. HKSPA needs no TAN (HIPINS `HKSPA:N`); HKSAL, HKKAZ and
//! HKCAZ go out with HKTAN process 4 and the bank exempts them with 3076
//! [PINTAN B.4.2.1.1 Schritt 1a, 2b (A)], answering the HKTAN with the
//! filler HITAN [PINTAN B.4.3.3].

use kontofux_fints::op::{Accounts, Balance, Paged, PayloadFormat, Statement, StatementFormat};
use kontofux_fints::types::{Amount, BankCode, Currency};

use super::{account, plain_bank};
use crate::business::values::{ACCOUNT, BIC, CAMT_052, IBAN, date, decimal, descriptor, touchdown};
use crate::dialogs::codes;
use crate::support::fixture::BANK_CODE;

fn eur(mantissa: i64) -> Amount {
    Amount { value: decimal(mantissa, 0), currency: Currency::new("EUR").unwrap() }
}

#[test]
fn the_login_installs_the_accounts_of_the_user_parameter_data() {
    // [Formals C.3.2.3] the UPD arrive with the answer to the
    // initialisation and are active at once; [E.3] HIUPD names the account
    // and its allowed transactions.
    let session = plain_bank();
    let user = session.state.user().expect("UPD installed");
    assert_eq!(user.version(), 3);
    assert_eq!(user.accounts().len(), 1);
    let upd_account = &user.accounts()[0];
    assert_eq!(upd_account.reference().iban().map(|iban| iban.as_str()), Some(IBAN));
    assert!(upd_account.permits(kontofux_fints::types::SegmentId::from_static("HKCCS")));
}

#[test]
fn hkspa_lists_the_sepa_accounts_with_their_bic() {
    // [Messages C.10.1.3] HKSPA without accounts asks for all of them;
    // HISPA answers with `ktz` [B.3.3]: SEPA flag, IBAN, BIC and the
    // national elements. The holder comes from the UPD of the same account.
    let mut session = plain_bank();
    let progress = session.execute(
        Accounts::all(),
        vector!("business/accounts/02-spa.request.fints"),
        vector!("business/accounts/02-spa.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
    let [listed] = reply.value().as_slice() else { panic!("expected one account, got {}", reply.value().len()) };
    let reference = listed.reference();
    assert_eq!(reference.iban().map(|iban| iban.as_str()), Some(IBAN));
    assert_eq!(reference.bic().map(|bic| bic.as_str()), Some(BIC));
    assert_eq!(reference.number(), Some(ACCOUNT));
    assert_eq!(reference.bank(), Some(&BankCode::germany(BANK_CODE).unwrap()));
    assert_eq!(listed.holder(), "Erika Mustermann");
}

#[test]
fn hksal_reports_the_booked_and_the_available_balance() {
    // [Messages C.2.1.2] HKSAL version 8 (the highest HISALS offers) with the
    // account as `kti` and "Alle Konten" N; HISAL: booked balance as `sdo`
    // [B.4] (C = credit), credit line and available amount.
    let mut session = plain_bank();
    let progress = session.execute(
        Balance::of(account()),
        vector!("business/balance/02-sal.request.fints"),
        vector!("business/balance/02-sal.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 3076, 20]);
    let balances = reply.into_value();
    assert_eq!(balances.booked().amount(), eur(1500));
    assert_eq!(balances.booked().date(), date(2026, 12, 4));
    assert_eq!(balances.booked().time(), None);
    assert_eq!(balances.pending(), None);
    assert_eq!(balances.credit_line(), Some(eur(1000)));
    assert_eq!(balances.available(), Some(eur(2500)));
}

/// The statement of November 2026 in the preferred format. camt is only
/// requested in the versions the application names (the statement contract
/// of `op::Statement`); these exchanges read camt.052.001.08.
fn november(format: StatementFormat) -> Statement {
    let camt = matches!(format, StatementFormat::Camt);
    let statement = Statement::of(account()).since(date(2026, 11, 1)).until(date(2026, 11, 30)).prefer(format);
    if camt { statement.camt_schemas([descriptor(CAMT_052)]) } else { statement }
}

#[test]
fn hkkaz_follows_the_touchdown_to_the_second_page() {
    // [Formals B.6.3] 3040 carries the touchdown as its parameter; the same
    // request repeated with it in "Aufsetzpunkt" continues, in the same
    // dialog [Messages C.2.1.1.1]; the MT940 may be cut anywhere, so the
    // fragments are joined before parsing.
    let mut session = plain_bank();
    let first = session.execute(
        november(StatementFormat::Mt940),
        vector!("business/statement-mt940/02-page.request.fints"),
        vector!("business/statement-mt940/02-page.response.fints"),
    );
    let first = session.accepted(first);
    assert_eq!(codes(first.feedback()), [10, 3076, 3040]);
    let point = first.touchdown().cloned().expect("a touchdown");
    assert_eq!(point, touchdown("0054-11-18-13.16.27.302113"));
    let second = session.execute(
        november(StatementFormat::Mt940).continue_from(point),
        vector!("business/statement-mt940/03-page.request.fints"),
        vector!("business/statement-mt940/03-page.response.fints"),
    );
    let second = session.accepted(second);
    assert_eq!(second.touchdown(), None);
    let pages = [first.into_value(), second.into_value()];
    let mut joined = Vec::new();
    for page in &pages {
        let booked = page.booked.as_ref().expect("booked transactions");
        assert_eq!(booked.format(), Some(&PayloadFormat::Mt940));
        let [fragment] = booked.payloads() else { panic!("one MT940 fragment per page, got {booked:?}") };
        joined.extend_from_slice(fragment.bytes());
        assert_eq!(page.pending, None);
    }
    assert!(joined.starts_with(b":20:STARTUMS\r\n") && joined.ends_with(b":62F:C261202EUR1500,00\r\n-"));
}

#[test]
fn hkcaz_follows_the_touchdown_and_returns_booked_and_pending_documents() {
    // [Messages C.2.3.1.1] HKCAZ names the camt format HICAZS offers
    // (camt.052.001.08); HICAZ returns booked camt documents and the
    // pending one separately; [Formals B.6.3] paging as for HKKAZ.
    let camt = descriptor("urn:iso:std:iso:20022:tech:xsd:camt.052.001.08");
    let mut session = plain_bank();
    let first = session.execute(
        november(StatementFormat::Camt),
        vector!("business/statement-camt/02-page.request.fints"),
        vector!("business/statement-camt/02-page.response.fints"),
    );
    let first = session.accepted(first);
    let point = first.touchdown().cloned().expect("a touchdown");
    assert_eq!(point, touchdown("CAMT-PAGE-2"));
    assert_eq!(
        first.value().booked.as_ref().and_then(|booked| booked.format()),
        Some(&PayloadFormat::Sepa(camt.clone()))
    );
    let second = session.execute(
        november(StatementFormat::Camt).continue_from(point),
        vector!("business/statement-camt/03-page.request.fints"),
        vector!("business/statement-camt/03-page.response.fints"),
    );
    let second = session.accepted(second);
    assert_eq!(codes(second.feedback()), [10, 3076, 20]);
    let pending = second.value().pending.clone().expect("pending transactions");
    assert_eq!(pending.format(), &PayloadFormat::Sepa(camt));
    assert!(pending.bytes().windows(4).any(|status| status == b"PDNG"));
}
