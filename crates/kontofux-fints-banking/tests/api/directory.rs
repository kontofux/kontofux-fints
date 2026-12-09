//! The optional bank directory (feature `directory`): from what the user
//! knows to what a setup and a transport need (README; GUIDE "Setup,
//! starting from the bank's name").

use kontofux_fints_banking::directory::{self, Directory, LookupError};
use kontofux_fints_banking::{Product, ProductId, Setup, UserId};

#[test]
fn a_bank_code_leads_to_a_setup_and_an_https_address() {
    let directory = Directory::sample();

    assert_eq!(directory::endpoint(&directory, "00000001"), Err(LookupError::SampleData), "sample data");
    let endpoint = directory::sample_endpoint(&directory, "00000001").unwrap();

    assert!(endpoint.url.starts_with("https://") && endpoint.url.contains(".invalid"), "{}", endpoint.url);
    assert!(endpoint.sample, "the sample says so");
    let product = Product::new(ProductId::new("TEST").unwrap(), "1").unwrap();
    let setup = Setup::builder(endpoint.bank.clone(), UserId::new("user").unwrap()).product(product).build();
    assert_eq!(setup.unwrap().bank().code(), "00000001");
}

#[test]
fn a_bank_picked_from_a_search_has_an_endpoint() {
    let directory = Directory::sample();
    let found = directory.search("beispielbank musterstadt", 5);

    let error = directory::endpoint_of(&directory, found[0]).unwrap_err();

    assert_eq!(error, LookupError::SampleData, "a sample is never offered for real banking");
    assert_eq!(found[0].name(), "Beispielbank Musterstadt");
}

#[test]
fn what_the_directory_cannot_answer_is_a_typed_error() {
    let directory = Directory::sample();

    assert_eq!(directory::sample_endpoint(&directory, "1234"), Err(LookupError::InvalidBankCode));
    assert_eq!(directory::sample_endpoint(&directory, "00000003"), Err(LookupError::UnknownBank));
}

#[test]
fn the_embedded_directory_is_real_data_with_https_endpoints() {
    let directory = Directory::embedded();
    let bank = directory.iter().find(|bank| bank.pin_tan_url().is_some()).expect("a bank with PIN/TAN access");

    let endpoint = directory::endpoint_of(&directory, bank).unwrap();

    assert!(!endpoint.sample, "the institute list is no sample");
    assert!(endpoint.url.starts_with("https://"), "{}", endpoint.url);
    assert_eq!(directory::endpoint(&directory, bank.bank_code().code()).unwrap(), endpoint);
}
