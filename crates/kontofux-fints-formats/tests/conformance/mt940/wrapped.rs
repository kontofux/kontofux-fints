//! The forms of [DK 8.2.5] that the other vectors do not show, in a
//! synthetic statement (`tests/vectors/mt940/wrapped.sta`): a related
//! reference, a debit with a funds code, and line ends inside a subfield
//! of `:86:`.

use super::{details, entry, only, read};
use crate::support::eur;

const STATEMENT: &str = "mt940/wrapped.sta";

#[test]
fn the_statement_is_read_without_diagnostics_and_its_balances_add_up() {
    // [DK 8.2.2] opening 310.25, a debit of 42.90 and a credit of 1250.00,
    // closing 1517.35; :21: carries a related reference.
    assert!(read(STATEMENT).is_clean());
    let statement = only(STATEMENT);
    let amounts: Vec<_> = statement.entries().iter().map(|entry| entry.amount()).collect();
    assert_eq!(amounts, [eur(-4_290), eur(125_000)]);
    assert_eq!(statement.sequence(), Some("12/1"));
}

#[test]
fn a_debit_mark_may_be_followed_by_the_funds_code() {
    // [DK 8.2.2] :61: `DR42,90`: debit "D", currency type "R"; not a
    // reversal, which is written `RD`.
    let statement = only(STATEMENT);
    let debit = entry(&statement, 0);
    assert_eq!(debit.amount(), eur(-4_290));
    assert!(!debit.is_reversal());
}

#[test]
fn a_line_end_inside_the_creditor_identifier_is_not_part_of_it() {
    // `?22CRED+DE98` <CR><LF> `ZZZ…`: the line end is no content.
    let statement = only(STATEMENT);
    assert_eq!(details(entry(&statement, 0)).references().creditor_id(), Some("DE98ZZZ09999999999"));
}

#[test]
fn a_line_end_inside_the_remittance_is_not_part_of_it() {
    // `?21SVWZ+… Mitarbei` <CR><LF> `ternummer 3381`: the subfield
    // continues on the next line.
    let statement = only(STATEMENT);
    assert_eq!(details(entry(&statement, 1)).remittance().unstructured(), ["Lohn Dezember Mitarbeiternummer 3381"]);
}

#[test]
fn the_remittance_continues_into_the_next_subfield_even_within_a_word() {
    // `?23SVWZ+… Dezem` `?24ber 2026 …`; [DK 8.2.4] subfields 20-29:
    // continued in the following subfield without repeating the identifier.
    let statement = only(STATEMENT);
    assert_eq!(details(entry(&statement, 0)).remittance().unstructured(), ["Abschlag Strom Dezember 2026 Vertrag 77"]);
}

#[test]
fn a_direct_debit_carries_its_text_key_extension() {
    // `?34993` on GVC 105 ([DK 8.2.7.2]).
    let statement = only(STATEMENT);
    let debit = details(entry(&statement, 0));
    assert_eq!((debit.code().gvc(), debit.code().text_key_extension()), (Some(105), Some(993)));
}
