//! Which side of a payment is the counterparty ([DK 7.1.7.4]), where banks
//! name one side only, the same account twice or an account by another
//! identification ([DK 7.1.8.4]).

use kontofux_fints_formats::{DiagnosticKind, Statement, TransactionDetails};

use super::{entry, only, read_bytes, single};
use crate::support::{has_at, iban, replaced};

const OWN: &str = "<IBAN>DE89370400440532013000</IBAN>";
const OTHER: &str = "<IBAN>DE17123456780000000001</IBAN>";

/// A statement of the account `own` (its `Id`) with one debit (a credit
/// where `credit`) whose parties are `debtor` and `creditor`.
fn statement(own: &str, credit: bool, parties: &str) -> Vec<u8> {
    let indicator = if credit { "CRDT" } else { "DBIT" };
    format!(
        "<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.08\"><BkToCstmrStmt><Stmt><Id>S</Id>\
         <Acct><Id>{own}</Id><Ownr><Nm>Max Mustermann</Nm></Ownr></Acct><Ntry><Amt Ccy=\"EUR\">5.00</Amt>\
         <CdtDbtInd>{indicator}</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><NtryDtls><TxDtls><RltdPties>{parties}\
         </RltdPties></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt></Document>"
    )
    .into_bytes()
}

/// `Dbtr` or `Cdtr` with a name and an account.
fn party(element: &str, name: &str, account: &str) -> String {
    format!("<{element}><Pty><Nm>{name}</Nm></Pty></{element}><{element}Acct><Id>{account}</Id></{element}Acct>")
}

fn read(document: &[u8]) -> Statement {
    read_bytes(document).unwrap().value.remove(0)
}

fn details(statement: &Statement) -> &TransactionDetails {
    single(entry(statement, 0))
}

#[test]
fn the_own_side_alone_is_no_counterparty() {
    // Whichever element the bank puts the account holder into.
    for (element, credit) in [("Cdtr", false), ("Dbtr", false), ("Cdtr", true), ("Dbtr", true)] {
        let statement = read(&statement(OWN, credit, &party(element, "Max Mustermann", OWN)));
        let details = details(&statement);
        assert_eq!(details.counterparty(), None, "{element}, credit: {credit}");
        let own = details.own_party().unwrap();
        assert_eq!((own.name(), own.iban()), (Some("Max Mustermann"), Some(&iban("DE89370400440532013000"))));
    }
}

#[test]
fn the_only_side_named_is_the_counterparty_if_its_account_is_another() {
    // A returned transfer the bank does not mark as a return: a credit
    // whose creditor is the payee of the original.
    for (element, credit) in [("Cdtr", true), ("Dbtr", false)] {
        let statement = read(&statement(OWN, credit, &party(element, "Muster Handel", OTHER)));
        let details = details(&statement);
        assert_eq!(details.counterparty().and_then(|party| party.name()), Some("Muster Handel"), "{element}");
        assert_eq!(details.own_party(), None);
    }
}

#[test]
fn the_only_side_named_is_the_own_one_by_its_iban_or_name_only() {
    let account = |element: &str, account: &str| format!("<{element}Acct><Id>{account}</Id></{element}Acct>");
    let name = |name: &str| format!("<Cdtr><Pty><Nm>{name}</Nm></Pty></Cdtr>");
    let number = "<Othr><Id>0532013000</Id></Othr>";
    // The creditor of a credit should be the holder.
    let sides = |own: &str, creditor: &str| {
        let statement = read(&statement(own, true, creditor));
        let details = details(&statement);
        (details.own_party().is_some(), details.counterparty().is_some())
    };
    for (own, creditor, expected) in [
        (OWN, name("max  MUSTERMANN"), (true, false)),
        (number, name("Max Mustermann"), (true, false)),
        (number, party("Cdtr", "Max Mustermann", OTHER), (true, false)),
        (OWN, account("Cdtr", OWN), (true, false)),
        // Somebody else, or nobody can tell.
        (OWN, name("Muster Handel"), (false, false)),
        (number, name("Muster Handel"), (false, false)),
        (number, party("Cdtr", "Muster Handel", OTHER), (false, false)),
        (number, account("Cdtr", OTHER), (false, false)),
        // The holder's name with another account: the other account of the
        // holder, or a virtual one of this.
        (OWN, party("Cdtr", "Max Mustermann", OTHER), (false, false)),
        (OWN, account("Cdtr", OTHER), (false, true)),
    ] {
        assert_eq!(sides(own, &creditor), expected, "{own}: {creditor}");
    }
}

#[test]
fn an_ultimate_party_is_the_own_one_only_on_a_side_known_to_be() {
    let ultimate = "<UltmtDbtr><Pty><Nm>Erika Mustermann</Nm></Pty></UltmtDbtr>";
    let named = |name: &str| format!("<Dbtr><Pty><Nm>{name}</Nm></Pty></Dbtr>");
    let creditor = |account: &str| party("Cdtr", "Muster Handel", account);
    let number = "<Othr><Id>0532013000</Id></Othr>";
    let third = "<IBAN>DE02120300000000202051</IBAN>";
    for (own, parties, expected) in [
        (OWN, party("Dbtr", "Max", OWN) + &creditor(number), true),
        (number, named("Max Mustermann") + &creditor(OTHER), true),
        // The counterparty has another account, so this side is the own one.
        (OWN, creditor(OTHER), true),
        (OWN, named("Muster GbR") + &creditor(OTHER), true),
        (OWN, party("Dbtr", "Muster GbR", third) + &creditor(OTHER), false),
        (OWN, named("Muster GbR") + &creditor(number), false),
        (number, named("Muster GbR") + &creditor(OTHER), false),
    ] {
        let statement = read(&statement(own, false, &format!("{parties}{ultimate}")));
        let own_party = details(&statement).own_party().and_then(|party| party.ultimate_name());
        assert_eq!(own_party, expected.then_some("Erika Mustermann"), "{own}: {parties}");
        assert_eq!(details(&statement).counterparty().and_then(|party| party.name()), Some("Muster Handel"));
    }
}

#[test]
fn the_same_account_on_both_sides_has_no_counterparty() {
    let parties = party("Dbtr", "Max Mustermann", OWN) + &party("Cdtr", "Max Mustermann", OWN);
    let statement = read(&statement(OWN, false, &parties));
    assert_eq!(details(&statement).counterparty(), None);
}

#[test]
fn another_account_of_the_same_holder_is_the_counterparty() {
    // A transfer between accounts of one holder: the name is the same, the
    // IBAN is not, and only the IBAN counts.
    for credit in [false, true] {
        let (mine, other) = if credit { ("Cdtr", "Dbtr") } else { ("Dbtr", "Cdtr") };
        let parties = party(mine, "Max Mustermann", OWN) + &party(other, "Max Mustermann", OTHER);
        let statement = read(&statement(OWN, credit, &parties));
        let counterparty = details(&statement).counterparty().unwrap();
        assert_eq!(counterparty.iban(), Some(&iban("DE17123456780000000001")));
        assert_eq!(counterparty.name(), Some("Max Mustermann"));
        // Nothing to say about the own side that the account does not.
        assert_eq!(details(&statement).own_party(), None);
    }
}

#[test]
fn a_name_without_an_account_is_not_taken_for_the_own_side() {
    // The holder's other account, whose IBAN the bank leaves out.
    let statement = read(&statement(OWN, false, "<Cdtr><Pty><Nm>Max Mustermann</Nm></Pty></Cdtr>"));
    assert_eq!(details(&statement).counterparty().and_then(|party| party.name()), Some("Max Mustermann"));
}

#[test]
fn without_an_iban_of_its_own_a_statement_takes_the_sides_as_they_are() {
    let own = "<Othr><Id>0532013000</Id></Othr>";
    let parties = party("Dbtr", "Max Mustermann", OWN) + &party("Cdtr", "Muster Handel", OTHER);
    let both = read(&statement(own, false, &parties));
    assert_eq!(details(&both).counterparty().and_then(|party| party.name()), Some("Muster Handel"));
    assert_eq!(both.account().account_number(), Some("0532013000"));
    // Only the debtor of a debit: nobody on the other side.
    let one = read(&statement(own, false, &party("Dbtr", "Max Mustermann", OWN)));
    assert_eq!(details(&one).counterparty(), None);
    assert_eq!(details(&one).own_party().and_then(|party| party.name()), Some("Max Mustermann"));
    // Only the creditor of a debit: taken as the other side, since the
    // statement does not say that it is its own account.
    let one = read(&statement(own, false, &party("Cdtr", "Muster Handel", OTHER)));
    assert_eq!(details(&one).counterparty().and_then(|party| party.name()), Some("Muster Handel"));
}

#[test]
fn the_own_ultimate_party_is_told_from_the_counterparty_s() {
    let statement = only("camt/camt053_v08_detailed.xml");
    let transfer = single(entry(&statement, 1));
    assert_eq!(transfer.counterparty().unwrap().ultimate_name(), None);
    assert_eq!(transfer.own_party().and_then(|party| party.ultimate_name()), Some("Erika Mustermann"));
    assert_eq!(transfer.initiating_party().and_then(|party| party.name()), Some("Muster Zahlungsdienst"));
    let report = only("camt/camt052_v02_detailed.xml");
    let transfer = single(entry(&report, 0));
    assert_eq!(transfer.initiating_party().and_then(|party| party.name()), Some("Muster Zahlungsdienst"));
    assert_eq!(transfer.own_party(), None);
}

#[test]
fn an_iban_given_as_another_identification_is_one() {
    // [DK 7.1.8.4] Othr/Id: an identification of any scheme, Max34Text.
    let other = |id: &str, scheme: &str| format!("<Othr><Id>{id}</Id>{scheme}</Othr>");
    let code = |code: &str| format!("<SchmeNm><Cd>{code}</Cd></SchmeNm>");
    let creditor = |account: &str| {
        let statement = read(&statement(OWN, false, &party("Cdtr", "Muster Handel", account)));
        let party = details(&statement).counterparty().unwrap();
        (party.iban().map(|iban| iban.as_str().to_owned()), party.account_number().map(str::to_owned))
    };
    let number = "DE17123456780000000001".to_owned();
    assert_eq!(creditor(&other(&number, "")), (Some(number.clone()), None));
    assert_eq!(creditor(&other(&number, &code("IBAN"))), (Some(number.clone()), None));
    // Another scheme, wrong check digits, a country the registry lacks.
    assert_eq!(creditor(&other(&number, &code("BBAN"))), (None, Some(number)));
    for id in ["DE00123456780000000001", "0000000001", "ZZ68539007547034123"] {
        assert_eq!(creditor(&other(id, "")), (None, Some(id.to_owned())), "{id}");
    }
}

#[test]
fn the_own_account_is_known_by_its_other_identification_as_well() {
    let own = "<Othr><Id>DE89370400440532013000</Id></Othr>";
    let statement = read(&statement(own, false, &party("Cdtr", "Max Mustermann", OWN)));
    assert_eq!(statement.account().iban(), Some(&iban("DE89370400440532013000")));
    assert_eq!(details(&statement).counterparty(), None);
}

#[test]
fn an_invalid_iban_is_kept_as_the_account_number() {
    let document = statement(OWN, false, &party("Cdtr", "Muster Handel", OTHER));
    let document = replaced(&document, "DE17123456780000000001", "DE00123456780000000001");
    let read = read_bytes(&document).unwrap();
    let creditor = details(&read.value[0]).counterparty().unwrap();
    assert_eq!((creditor.iban(), creditor.account_number()), (None, Some("DE00123456780000000001")));
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAccount, "CdtrAcct"));
}
