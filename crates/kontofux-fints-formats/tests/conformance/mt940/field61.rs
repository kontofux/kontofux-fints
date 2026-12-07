//! The statement fields and field `:61:`: [DK 8.1], [DK 8.2.2].

use kontofux_fints_formats::{BalanceKind, Currency, EntryStatus};

use super::{details, entry, only, read};
use crate::support::{date, eur, iban, variant};

#[test]
fn the_statement_has_its_reference_account_and_number() {
    // [DK 8.2.2] :20: transaction reference, :25: "BLZ/German account
    // number", :28C: statement number "/" sheet number.
    let statement = only("mt940/statement.sta");
    assert_eq!(statement.id(), Some("STARTUMSE"));
    assert_eq!(statement.account().bank_code(), Some("37040044"));
    assert_eq!(statement.account().account_number(), Some("0532013000"));
    assert_eq!(statement.account().iban(), None);
    assert_eq!(statement.sequence(), Some("42/1"));
}

#[test]
fn an_account_may_be_given_as_iban() {
    // [DK 8.2.2] :25: "or IBAN" (footnote 48: by agreement).
    let document = variant("mt940/statement.sta", ":25:37040044/0532013000", ":25:DE89370400440532013000");
    let statement = super::read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(statement.account().iban(), Some(&iban("DE89370400440532013000")));
    assert_eq!(statement.account().account_number(), None);
}

#[test]
fn an_account_may_be_given_as_bic_and_account_number() {
    // [DK 8.2.2] :25: "or BIC/German account number".
    let document = variant("mt940/statement.sta", ":25:37040044/0532013000", ":25:COBADEFFXXX/0532013000");
    let statement = super::read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(statement.account().bic().map(|bic| bic.as_str()), Some("COBADEFFXXX"));
    assert_eq!(statement.account().account_number(), Some("0532013000"));
    assert_eq!(statement.account().bank_code(), None);
}

#[test]
fn balances_have_their_kind_date_and_signed_amount() {
    // [DK 8.2.2] :60F: opening, :62F: closing, :64: current value date
    // balance, :65: future value date balance; C credit, D debit.
    let statement = only("mt940/statement.sta");
    let balances: Vec<_> =
        statement.balances().iter().map(|balance| (balance.kind(), balance.date(), balance.amount())).collect();
    assert_eq!(
        balances,
        [
            (BalanceKind::Opening, Some(date(2026, 11, 17)), eur(123_456)),
            (BalanceKind::Closing, Some(date(2026, 11, 18)), eur(123_456)),
            (BalanceKind::Available, Some(date(2026, 11, 18)), eur(123_456)),
            (BalanceKind::ForwardAvailable, Some(date(2026, 11, 19)), eur(123_456)),
        ]
    );
    assert_eq!(statement.currency(), Some(Currency::EUR));
}

#[test]
fn a_debit_balance_is_negative() {
    // [DK 8.2.2] :62F: debit/credit ID "D = Debit".
    let statement = only("mt940/dates.sta");
    assert_eq!(statement.balance(BalanceKind::Closing).unwrap().amount(), eur(-300));
}

#[test]
fn the_opening_balance_of_the_first_statement_has_no_date() {
    // [DK 8.2.2] :60F: posting date "or '000000' for the first statement".
    let statement = only("mt940/dates.sta");
    let opening = statement.balance(BalanceKind::Opening).unwrap();
    assert_eq!((opening.date(), opening.amount()), (None, eur(0)));
}

#[test]
fn an_entry_has_value_date_booking_date_and_signed_amount() {
    // [DK 8.2.2] :61: value date YYMMDD, posting date MMDD, C/D, amount.
    let statement = only("mt940/statement.sta");
    let debit = entry(&statement, 1);
    assert_eq!(debit.value_date(), Some(date(2026, 11, 18)));
    assert_eq!(debit.booking_date(), Some(date(2026, 11, 18)));
    assert_eq!(debit.amount(), eur(-2_050));
    assert!(!debit.is_reversal());
}

#[test]
fn a_credit_mark_may_be_followed_by_the_funds_code() {
    // [DK 8.2.2] :61: "Currency type: the third letter of the currency
    // code, if it is required for distinction": `CR155,34` is a credit of
    // 155.34 (the example of [DK 8.2.5] has the same form).
    let statement = only("mt940/statement.sta");
    let credit = entry(&statement, 0);
    assert_eq!(credit.amount(), eur(15_534));
    assert!(!credit.is_reversal());
}

#[test]
fn a_reversal_of_a_debit_is_a_credit_and_a_reversal_of_a_credit_a_debit() {
    // [DK 8.2.2] :61: "RC = Reversal Credit", "RD = Reversal Debit"; in the
    // SWIFT standard RC reverses a credit (a debit entry) and RD reverses a
    // debit (a credit entry). The amount keeps the sign of what the entry
    // does to the balance: the balances of the vector add up only so.
    let statement = only("mt940/statement.sta");
    let reversed_debit = entry(&statement, 2);
    assert!(reversed_debit.is_reversal());
    assert_eq!(reversed_debit.amount(), eur(2_050));
    let reversed_credit = entry(&statement, 3);
    assert!(reversed_credit.is_reversal());
    assert_eq!(reversed_credit.amount(), eur(-15_534));
}

#[test]
fn entries_of_an_mt940_are_booked_and_have_one_transaction_each() {
    // [DK 8.2.2]: a :61:/:86: block is one booking ([Messages C.2.1.1.1.1]:
    // "Eine Buchungsposition besteht aus einem :61:/:86:-Block").
    let statement = only("mt940/statement.sta");
    assert_eq!(statement.entries().len(), 4);
    for entry in statement.entries() {
        assert_eq!(entry.status(), EntryStatus::Booked);
        assert_eq!(entry.transactions().len(), 1);
        assert!(entry.batch().is_none());
    }
}

#[test]
fn the_transaction_type_and_the_bank_reference_come_from_field_61() {
    // [DK 8.2.2] :61: constant "N" and posting key ([DK 8.2.3]), customer
    // reference, "//", bank reference.
    let statement = only("mt940/statement.sta");
    let credit = entry(&statement, 0);
    assert_eq!(details(credit).code().swift(), Some("NTRF"));
    assert_eq!(credit.bank_reference(), Some("BANKREF-0001"));
    assert_eq!(details(entry(&statement, 1)).code().swift(), Some("NDDT"));
    assert_eq!(details(entry(&statement, 2)).code().swift(), Some("NRTI"));
}

#[test]
fn a_customer_reference_is_kept_and_nonref_is_absent() {
    // [DK 8.2.2] :61: customer reference, "If not filled in, NONREF is
    // inserted (e.g. in case of cheque number)".
    let statement = only("mt940/statement.sta");
    assert_eq!(details(entry(&statement, 0)).references().customer(), None);
    let cheque = &read("mt940/two_days.sta").value[1];
    assert_eq!(details(entry(cheque, 0)).references().customer(), Some("4711"));
    assert_eq!(entry(cheque, 0).bank_reference(), Some("BANKREF-0006"));
}

#[test]
fn original_amount_and_charges_come_from_the_further_information() {
    // [DK 8.2.2] :61: further information "/OCMT/3a..15d/" and
    // "/CHGS/3a..15d/", after CR LF.
    let statement = only("mt940/statement.sta");
    let returned = details(entry(&statement, 2));
    assert_eq!(returned.original_amount(), Some(eur(2_050)));
    assert_eq!(returned.charges(), Some(eur(300)));
    assert_eq!(details(entry(&statement, 0)).original_amount(), None);
}

#[test]
fn an_mt940_transaction_has_no_amount_of_its_own() {
    // The amount of :61: is the entry's; the details carry none, and the
    // flat view takes the entry's.
    let statement = only("mt940/statement.sta");
    assert_eq!(details(entry(&statement, 0)).amount(), None);
    let amounts: Vec<_> = statement.transactions().map(|transaction| transaction.amount()).collect();
    assert_eq!(amounts, [Some(eur(15_534)), Some(eur(-2_050)), Some(eur(2_050)), Some(eur(-15_534))]);
}

#[test]
fn an_entry_date_takes_the_year_closest_to_the_value_date() {
    // [DK 8.2.2] :61: posting date MMDD has no year: booked on 31 December
    // with value 2 January, or booked on 2 January with value 31 December.
    let statement = only("mt940/dates.sta");
    let late = entry(&statement, 0);
    assert_eq!((late.value_date(), late.booking_date()), (Some(date(2027, 1, 2)), Some(date(2026, 12, 31))));
    let early = entry(&statement, 1);
    assert_eq!((early.value_date(), early.booking_date()), (Some(date(2026, 12, 31)), Some(date(2027, 1, 2))));
}

#[test]
fn an_entry_without_entry_date_has_no_booking_date() {
    // [DK 8.2.2] :61: posting date is optional (status O).
    let statement = only("mt940/dates.sta");
    let fee = entry(&statement, 2);
    assert_eq!((fee.value_date(), fee.booking_date()), (Some(date(2027, 1, 2)), None));
    assert_eq!(fee.amount(), eur(-500));
}

#[test]
fn six_digit_dates_lie_between_1980_and_2079() {
    // [DK 8.1] rule 10: YY > 79 is 19YY, otherwise 20YY.
    let statement = only("mt940/dates.sta");
    assert_eq!(entry(&statement, 3).value_date(), Some(date(1980, 1, 1)));
    assert_eq!(entry(&statement, 4).value_date(), Some(date(2078, 12, 31)));
}

#[test]
fn the_year_79_is_2079() {
    // [DK 8.1] rule 10: "If YY > 79 then YYMMDD = 19YYMMDD else YYMMDD =
    // 20YYMMDD".
    let document = variant("mt940/dates.sta", ":61:781231C1,00", ":61:790101C1,00");
    let statement = super::read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(entry(&statement, 4).value_date(), Some(date(2079, 1, 1)));
}

#[test]
fn a_reversal_mark_may_be_followed_by_the_funds_code() {
    // [DK 8.2.2] :61: debit/credit ID `RD`, then the optional currency type
    // (third letter of the currency code): `RDR20,50` is `RD20,50`.
    let original = only("mt940/statement.sta");
    let document = variant("mt940/statement.sta", "RD20,50NRTI", "RDR20,50NRTI");
    let statement = super::read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(entry(&statement, 2), entry(&original, 2));
}

#[test]
fn an_amount_may_end_with_its_decimal_comma() {
    // [DK 8.1] format d: "The integer part must contain at least one
    // position. A decimal character (comma) must be included": `25,` is
    // 25.00.
    let statement = only("mt940/sepa_details.sta");
    assert_eq!(entry(&statement, 0).amount(), eur(-2_500));
}

#[test]
fn kref_as_customer_reference_points_to_field_86_and_is_no_reference_itself() {
    // [DK 8.2.2] :61: customer reference: "If KREF+ is inserted, the
    // reference number is specified in Tag :86:".
    let statement = &read("mt940/two_days.sta").value[0];
    let references = details(entry(statement, 0)).references();
    assert_eq!((references.customer(), references.payment_information_id()), (None, Some("PMTINF-0001")));
}
