//! What an MT940 says beyond the common fields ([DK 8.2.2], [DK 8.2.4]):
//! values followed by text, accounts named twice, the amounts of returns
//! and of other currencies, and what the model has no place for.

use kontofux_fints_formats::{Currency, DiagnosticKind};

use super::{details, entry, only, read, read_bytes};
use crate::support::{eur, has_at, iban, variant};

const DETAILED: &str = "mt940/detailed.sta";

#[test]
fn text_behind_a_value_is_remittance_text_of_its_own() {
    // [DK 8.2.4]: a value continues "in the following subfield" only "if
    // the length is exceeded"; EREF+ and IBAN+ are followed by text here.
    let statement = only(DETAILED);
    let transfer = details(entry(&statement, 0));
    assert_eq!(transfer.references().end_to_end_id(), Some("RE-42"));
    assert_eq!(transfer.remittance().unstructured(), ["Miete Dezember", "Wohnung 7"]);
}

#[test]
fn iban_and_bic_stand_beside_an_old_account_number_and_bank_code() {
    // [DK 8.2.4] ?30 and ?31 of a payment that is no SEPA payment have the
    // German bank code and account number.
    let statement = only(DETAILED);
    let payee = details(entry(&statement, 0)).counterparty().unwrap();
    assert_eq!(payee.iban(), Some(&iban("DE17123456780000000001")));
    assert_eq!(payee.bic().map(|bic| bic.as_str()), Some("BANKDEFFXXX"));
    assert_eq!((payee.account_number(), payee.bank_code()), (Some("0000000001"), Some("12345678")));
}

#[test]
fn both_reference_parties_and_the_originator_are_read() {
    // [DK 8.2.4] ABWA+ and ABWE+ of an outgoing transfer: the payer's is
    // the account owner's; DEBT+ "Originators Identification Code".
    let statement = only(DETAILED);
    let transfer = details(entry(&statement, 0));
    assert_eq!(transfer.counterparty().unwrap().ultimate_name(), Some("Muster Tochter"));
    let own = transfer.own_party().unwrap();
    assert_eq!((own.ultimate_name(), own.name(), own.iban()), (Some("Max Holding"), None, None));
    assert_eq!(transfer.references().originator_id(), Some("ORIG-0001"));
}

#[test]
fn an_unknown_subfield_and_further_information_are_kept() {
    let read = read(DETAILED);
    let transfer = details(entry(&read.value[0], 0));
    let others: Vec<_> = transfer.other_fields().iter().map(|field| (field.name(), field.value())).collect();
    assert_eq!(others, [("?99", "intern")]);
    assert_eq!(transfer.additional_information(), Some("Filiale 12"));
    assert!(transfer.original_amount().is_some_and(|amount| amount.currency == Currency::new("USD").unwrap()));
    assert!(has_at(&read.diagnostics, DiagnosticKind::UnknownField, ":86:?99"));
    assert!(!format!("{read:?}").contains("intern"));
}

#[test]
fn the_amounts_of_a_return_come_from_its_keywords() {
    // [DK 8.2.4] OAMT+ and COAM+ say what /OCMT/ and /CHGS/ of :61: say
    // ([DK 8.2.2]: "In case of returned SEPA direct debits, the original
    // amount has to be allocated to the field /OCMT/ and the sum of all
    // charges as well as the interest equalisation to the field /CHGS/").
    let statement = only(DETAILED);
    let returned = details(entry(&statement, 1));
    assert_eq!((returned.original_amount(), returned.charges()), (Some(eur(2_050)), Some(eur(300))));
}

#[test]
fn an_amount_that_differs_from_field_61_is_kept_aside() {
    let document = variant("mt940/sepa_details.sta", "?24OAMT+20,50", "?24OAMT+viel");
    let document = crate::support::replaced(&document, "COAM+3,00", "COAM+4,00");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let returned = details(entry(&statement, 1));
    assert_eq!((returned.original_amount(), returned.charges()), (Some(eur(2_050)), Some(eur(300))));
    let others: Vec<_> = returned.other_fields().iter().map(|field| (field.name(), field.value())).collect();
    assert_eq!(others, [("OAMT+", "viel"), ("COAM+", "4,00")]);
    // Where both agree there is nothing to keep.
    assert!(details(entry(&only("mt940/sepa_details.sta"), 1)).other_fields().is_empty());
}

#[test]
fn amounts_in_the_description_fields_are_read() {
    // [DK 8.2.4] footnote 51: "?20/OCMT/FRF1000,/?21/CHGS/EUR2,1/" where
    // field 61 has none. The text stays.
    let statement = only(DETAILED);
    let payment = details(entry(&statement, 2));
    let francs = payment.original_amount().unwrap();
    assert_eq!((francs.currency.as_str(), francs.value.to_minor_units(2)), ("CHF", Some(480)));
    assert_eq!(payment.charges(), Some(eur(30)));
    assert_eq!(payment.remittance().unstructured().len(), 3);
}

#[test]
fn an_invalid_account_and_text_key_keep_their_text() {
    let read = read(DETAILED);
    let returned = details(entry(&read.value[0], 1));
    let debtor = returned.counterparty().unwrap();
    assert_eq!((debtor.iban(), debtor.account_number()), (None, Some("DE00123456780000000001")));
    assert_eq!(returned.other_fields().iter().map(|field| field.value()).collect::<Vec<_>>(), ["ab"]);
    assert!(has_at(&read.diagnostics, DiagnosticKind::InvalidAccount, ":86:?31"));
}

#[test]
fn a_cheque_has_its_number() {
    // [DK 8.2.4] EREF+: "the constant value „SCHECK-NR. “, followed by the
    // cheque number".
    let statement = only(DETAILED);
    assert_eq!(details(entry(&statement, 1)).references().cheque_number(), Some("0000123456"));
}

#[test]
fn an_unreadable_entry_keeps_its_fields() {
    let document = variant(DETAILED, "D12,50NTRF", "D12,5,0NTRF");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let [unreadable] = statement.unreadable() else { panic!("{:?}", statement.unreadable()) };
    let content = unreadable.content().unwrap();
    assert!(content.starts_with(":61:2611251125D12,5,0NTRFNONREF//BANKREF-0021\n/OCMT/USD13,56/"), "{content}");
    assert!(content.contains("\n:86:116?00SEPA-UEBERWEISUNG?20EREF+RE-42"), "{content}");
    assert!(!format!("{unreadable:?}").contains("RE-42"));
}

#[test]
fn the_content_of_an_unreadable_entry_is_bounded() {
    let mut limits = kontofux_fints_formats::Limits::default();
    limits.max_text_len = 300;
    let document = variant(DETAILED, "D12,50NTRF", "D12,5,0NTRF");
    let read = kontofux_fints_formats::mt940::read(&document, &limits).unwrap();
    assert_eq!(read.value[0].unreadable()[0].content().map(str::len), Some(300));
}
