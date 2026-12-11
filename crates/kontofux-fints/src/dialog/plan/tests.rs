//! Which account of the user parameter data a reference names.

use super::*;
use crate::types::{BankCode, Iban};

fn account(iban: Option<&str>, number: &str, subaccount: Option<&str>) -> Account {
    let bank = BankCode::new(280, "12345678").unwrap();
    let national = AccountRef::national(number, subaccount, bank).unwrap();
    let reference = match iban {
        Some(iban) => AccountRef::sepa(Iban::parse(iban).unwrap(), None)
            .with_national(number, subaccount, national.bank().unwrap().clone())
            .unwrap(),
        None => national,
    };
    Account {
        reference,
        holder: String::new(),
        product_name: None,
        currency: None,
        permitted: Vec::new(),
        complete_list: false,
        limit: None,
        transaction_limits: Vec::new(),
    }
}

#[test]
fn sub_accounts_that_share_a_number_are_told_apart() {
    // HIUPD may omit the IBAN (Formals E.3), currency
    // accounts and depots share the number.
    let accounts = [account(None, "1234567890", None), account(None, "1234567890", Some("USD"))];
    let bank = BankCode::new(280, "12345678").unwrap();
    let usd = AccountRef::national("1234567890", Some("USD"), bank.clone()).unwrap();
    assert_eq!(matching(&accounts, &usd).and_then(|known| known.reference().subaccount()), Some("USD"));
    let plain = AccountRef::national("1234567890", None, bank).unwrap();
    assert_eq!(matching(&accounts, &plain).map(|known| known.reference().subaccount()), Some(None));
}

#[test]
fn several_candidates_are_no_match() {
    let accounts = [account(None, "1234567890", None), account(None, "1234567890", None)];
    let bank = BankCode::new(280, "12345678").unwrap();
    assert!(matching(&accounts, &AccountRef::national("1234567890", None, bank).unwrap()).is_none());
}

#[test]
fn an_iban_decides_where_both_name_one_and_never_matches_another_iban() {
    let iban = "DE89370400440532013000";
    let accounts = [account(Some(iban), "0532013000", None), account(None, "0532013000", Some("01"))];
    let asked = AccountRef::sepa(Iban::parse(iban).unwrap(), None);
    assert_eq!(matching(&accounts, &asked).map(|known| known.reference().subaccount()), Some(None));
    let other = AccountRef::sepa(Iban::parse("DE02120300000000202051").unwrap(), None)
        .with_national("0532013000", None, BankCode::new(280, "12345678").unwrap())
        .unwrap();
    assert!(matching(&accounts[..1], &other).is_none());
}
