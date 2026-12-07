//! The example of the DFÜ agreement, [DK 8.2.5], with synthetic accounts
//! and parties (`tests/vectors/mt940/dk_example.sta`, local-only: skipped
//! where it is absent). `wrapped` checks the same forms with a synthetic
//! statement.

use kontofux_fints_formats::Statement;

use super::{details, entry, read_bytes};
use crate::support::{eur, spec_vector};

/// The one statement of the example, if it is kept locally.
fn example() -> Option<Statement> {
    let read = read_bytes(&spec_vector("mt940/dk_example.sta")?).unwrap();
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let [statement] = <[Statement; 1]>::try_from(read.value).unwrap();
    Some(statement)
}

#[test]
fn the_example_is_read_without_diagnostics_and_its_balances_add_up() {
    // [DK 8.2.5]: opening 2200.95, a credit of 155.34 and a debit of 20.50,
    // closing 2335.79; :21: carries a related reference ([DK 8.2.2]).
    let Some(statement) = example() else { return };
    let amounts: Vec<_> = statement.entries().iter().map(|entry| entry.amount()).collect();
    assert_eq!(amounts, [eur(15_534), eur(-2_050)]);
    assert_eq!(statement.sequence(), Some("5/1"));
}

#[test]
fn a_debit_mark_may_be_followed_by_the_funds_code() {
    // [DK 8.2.5] `DR20,50`: debit "D", currency type "R" ([DK 8.2.2] :61:);
    // not a reversal, which is written `RD`.
    let Some(statement) = example() else { return };
    let debit = entry(&statement, 1);
    assert_eq!(debit.amount(), eur(-2_050));
    assert!(!debit.is_reversal());
}

#[test]
fn a_line_break_inside_the_creditor_identifier_is_not_part_of_it() {
    // [DK 8.2.5] `?22CRED+DE5` <CR><LF> `4ZZZ…`: the line end is no content.
    let Some(statement) = example() else { return };
    assert_eq!(details(entry(&statement, 1)).references().creditor_id(), Some("DE98ZZZ09999999999"));
}

#[test]
fn a_line_break_inside_the_remittance_is_not_part_of_it() {
    // [DK 8.2.5] `?22734` <CR><LF> `und…`: the subfield continues on the
    // next line.
    let Some(statement) = example() else { return };
    assert_eq!(details(entry(&statement, 0)).remittance().unstructured(), ["Gehalt Oktober Personalnummer 4711"]);
}

#[test]
fn the_remittance_continues_into_the_next_subfield_even_within_a_word() {
    // [DK 8.2.5] `?23SVWZ+Insurance premium 2` `?24013`; [DK 8.2.4]
    // subfields 20-29: "continued in the following subfield without
    // repeating the identifier".
    let Some(statement) = example() else { return };
    assert_eq!(details(entry(&statement, 1)).remittance().unstructured(), ["Versicherungsbeitrag 2013"]);
}

#[test]
fn the_sequence_type_of_a_direct_debit_is_the_text_key_extension() {
    // [DK 8.2.5] `?34991` on GVC 105; [DK 8.2.7.2]: optional for GVC 104 and
    // 105, 991 FRST (first direct debit).
    let Some(statement) = example() else { return };
    let debit = details(entry(&statement, 1));
    assert_eq!((debit.code().gvc(), debit.code().text_key_extension()), (Some(105), Some(991)));
}
