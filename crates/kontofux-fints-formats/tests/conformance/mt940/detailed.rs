//! What an MT940 says beyond the common fields ([DK 8.2.2], [DK 8.2.4]):
//! values followed by text, accounts named twice, the amounts of returns
//! and of other currencies, and what the model has no place for.

use kontofux_fints_formats::{Currency, DiagnosticKind};

use super::{details, entry, only, read, read_bytes};
use crate::support::{eur, has_at, iban, variant};

const DETAILED: &str = "mt940/detailed.sta";

#[test]
fn text_behind_an_iban_and_a_purpose_code_is_remittance_text_of_its_own() {
    // An IBAN has the length of its country and check digits, a purpose
    // code four letters: PURP+ and IBAN+ are followed by text here.
    let statement = only(DETAILED);
    let transfer = details(entry(&statement, 0));
    assert_eq!(transfer.references().end_to_end_id(), Some("RE-42"));
    assert_eq!(transfer.remittance().purpose_code(), Some("RENT"));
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
fn a_value_goes_on_whatever_the_width_of_its_subfields() {
    // [DK 8.2.4] "..27" is the most a subfield has, not the least a value
    // has to fill to go on: 24 characters, and a wrap at a word.
    let document = variant(
        DETAILED,
        "?20EREF+RE-42?21DEBT+ORIG-0001\r\n?22ABWA+Max Holding?23ABWE+Muster Tochter?24PURP+RENT",
        "?20EREF+2026110412345678901?212345678901234\r\n?22ABWE+Muster Verwaltungs?23gesellschaft mbH?24PURP+RENT",
    );
    let statement = read_bytes(&document).unwrap().value.remove(0);
    let transfer = details(entry(&statement, 0));
    assert_eq!(transfer.references().end_to_end_id(), Some("20261104123456789012345678901234"));
    assert_eq!(transfer.counterparty().unwrap().ultimate_name(), Some("Muster Verwaltungsgesellschaft mbH"));
}

#[test]
fn the_payer_s_words_state_no_amounts() {
    // [DK 8.2.4] footnote 51 has /OCMT/ and /CHGS/ in the remittance
    // information as well, where a payer can write the same.
    let statement = only(DETAILED);
    let payment = details(entry(&statement, 2));
    assert_eq!((payment.original_amount(), payment.charges()), (None, None));
    assert_eq!(payment.remittance().unstructured()[0], "/OCMT/CHF4,80/");
    for purpose in [
        "?20SVWZ+/OCMT/USD999,/?21/CHGS/USD9,/",
        "?20EREF+X?21SVWZ+Miete?22/OCMT/USD999,/",
        "?20PURP+SALA?21/OCMT/USD999,/",
        // Keywords, in a payment that is no return, and behind the text.
        "?20OAMT+999,?21COAM+9,",
        "?20SVWZ+Miete?21OAMT+999,?22COAM+9,",
    ] {
        let document = variant(DETAILED, "?20/OCMT/CHF4,80/?21/CHGS/EUR0,30/?22Auslandszahlung", purpose);
        let statement = read_bytes(&document).unwrap().value.remove(0);
        let payment = details(entry(&statement, 2));
        assert_eq!((payment.original_amount(), payment.charges()), (None, None), "{purpose}");
    }
    // In a return the amounts stand before the text.
    let document = variant(DETAILED, "?21COAM+3,00?22OAMT+EUR 20,50\r\n?23SVWZ+RETURN", "?21SVWZ+RETURN?22OAMT+999,");
    let statement = read_bytes(&document).unwrap().value.remove(0);
    assert_eq!(details(entry(&statement, 1)).original_amount(), None);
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
