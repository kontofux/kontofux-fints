//! The creditor identifier ([DK 2.2.2] "Creditor Identifier (CI)"): its
//! shape, its check digits (ISO 7064 MOD 97-10), and its place in the
//! document.

use kontofux_fints_formats::pain008::CreditorId;
use kontofux_fints_formats::{InvalidReason, InvalidValue};

use super::{CREDITOR_ID, core_first, created, creditor, from_erika, outcome};
use crate::support::date;
use kontofux_fints_formats::pain008::Initiation;

#[test]
fn the_bundesbank_test_identifier_is_valid() {
    // [DK 2.2.2]: country code, check digits, business code, national
    // identifier; DE98ZZZ09999999999 is the Bundesbank's identifier for
    // tests.
    let id = CreditorId::new(CREDITOR_ID).unwrap();
    assert_eq!(id.as_str(), CREDITOR_ID);
    assert_eq!(id.to_string(), CREDITOR_ID);
}

#[test]
fn the_check_digits_are_computed_without_the_business_code() {
    // [DK 2.2.2] "Disregard positions 5 to 7": the business code may be any
    // letters or digits without changing the check digits.
    assert!(CreditorId::new("DE98ABC09999999999").is_ok());
    assert!(CreditorId::new("DE9812309999999999").is_ok());
    assert!(CreditorId::new("DE09ZZZ00000000001").is_ok());
}

#[test]
fn wrong_check_digits_are_refused() {
    // [DK 2.2.2] MOD 97-10. The DK's own illustration DE00ZZZ00099999999
    // (2.2.2.7, example) has placeholder check digits; the computation
    // gives 10.
    for wrong in ["DE97ZZZ09999999999", "DE00ZZZ00099999999", "DE98ZZZ09999999998"] {
        assert_eq!(
            CreditorId::new(wrong),
            Err(InvalidValue::new("creditor identifier", InvalidReason::Checksum)),
            "{wrong}"
        );
    }
}

#[test]
fn the_check_digits_treat_letters_without_regard_to_case() {
    // [DK 2.2.2] "substituting 'A' or an 'a' with 10, 'B' or 'b' with 11";
    // the schema's pattern allows both cases. The identifier is kept as
    // written.
    let lower = CreditorId::new("de98zzz09999999999").unwrap();
    assert_eq!(lower.as_str(), "de98zzz09999999999");
}

#[test]
fn the_shape_is_refused_where_it_does_not_fit_the_pattern() {
    // [XSD pain.008.001.08_GBIC_5] GenericPersonIdentification1_SDD/Id:
    // two letters, two digits, three characters of the basic set, then 1
    // to 28 more: 8 to 35 characters.
    for wrong in [
        "",
        "D98ZZZ09999999999",
        "DE9XZZZ09999999999",
        "DE98ZZZ",
        "DE98ZZZ0999999999999999999999999999",
        "DE98ZZZ09999 99999",
        "DE98ZZZ0999999999Ä",
        "1E98ZZZ09999999999",
    ] {
        assert_eq!(
            CreditorId::new(wrong),
            Err(InvalidValue::new("creditor identifier", InvalidReason::Checksum)),
            "{wrong:?}"
        );
    }
}

#[test]
fn the_identifier_is_printed_in_debug_output() {
    // It names a creditor (a business), not a person.
    assert!(format!("{:?}", CreditorId::new(CREDITOR_ID).unwrap()).contains(CREDITOR_ID));
}

#[test]
fn the_identifier_goes_once_into_the_payment_information() {
    // [DK 2.2.2.5] CdtrSchmeId: "It is recommended that the CI in a payment
    // instruction information is always the same": written once, on the
    // payment information level, not per transaction.
    let xml = super::written(&core_first().with_debit(from_erika()), "pain.008.001.08");
    assert_eq!(xml.matches("<CdtrSchmeId>").count(), 1, "{xml}");
    assert_eq!(xml.matches(CREDITOR_ID).count(), 1, "{xml}");
}

#[test]
fn a_document_needs_no_more_than_a_valid_identifier() {
    let initiation = Initiation::new(
        "MSG-1",
        created(),
        creditor(),
        CreditorId::new("DE98ZZZ09999999999").unwrap(),
        date(2026, 12, 1),
    )
    .with_debit(from_erika());
    assert_eq!(outcome(&initiation), Ok(()));
}
