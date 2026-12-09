//! Tests of the setup and the access id.

use super::*;
use crate::types::InvalidReason;

fn builder() -> SetupBuilder {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
}

fn product() -> Product {
    Product::new(ProductId::new("0123456789ABCDEF").unwrap(), "1.0").unwrap()
}

#[test]
fn a_setup_needs_a_product() {
    assert_eq!(builder().build().unwrap_err(), SetupIncomplete::MissingProduct);
    let setup = builder().product(product()).build().unwrap();
    assert_eq!(setup.product().id().as_str(), "0123456789ABCDEF");
    assert_eq!(setup.product().version(), "1.0");
}

#[test]
fn defaults_are_the_documented_ones() {
    let setup = builder().product(product()).build().unwrap();
    assert_eq!(setup.language(), Language::BankDefault);
    assert_eq!(setup.protocol(), None);
    assert_eq!(setup.customer(), None);
    assert_eq!(setup.conformance(), Conformance::Tolerant);
    assert_eq!(setup.limits(), &Limits::default());
    assert_eq!(setup.quirks(), &QuirkTable::builtin());
}

#[test]
fn options_are_applied() {
    let setup = builder()
        .product(product())
        .customer(CustomerId::new("customer").unwrap())
        .language(Language::German)
        .protocol(Protocol::FinTs300)
        .conformance(Conformance::Strict)
        .build()
        .unwrap();
    assert_eq!(setup.customer().unwrap().as_str(), "customer");
    assert_eq!(setup.language(), Language::German);
    assert_eq!(setup.protocol(), Some(Protocol::FinTs300));
    assert_eq!(setup.conformance(), Conformance::Strict);
}

#[test]
fn an_access_id_treats_a_missing_customer_as_the_user() {
    let implicit = builder().product(product()).build().unwrap();
    let explicit = builder().customer(CustomerId::new("user").unwrap()).product(product()).build().unwrap();
    let other = builder().customer(CustomerId::new("firm").unwrap()).product(product()).build().unwrap();
    assert_eq!(implicit.access(), explicit.access());
    assert_ne!(implicit.access(), other.access());
    assert_eq!(implicit.access().customer().as_str(), "user");
    assert!(!format!("{:?}", implicit.access()).contains("\"user\""), "the user id is personal data");
}

#[test]
fn an_access_id_round_trips_through_its_canonical_bytes() {
    let id = AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new("müller").unwrap(), None);
    let bytes = id.to_bytes();
    assert_eq!(&bytes[..11], b"\x01\x18\x0810010010");
    assert_eq!(AccessId::from_bytes(&bytes).unwrap(), id);
    // One byte per character, so that the form is short enough for a file name.
    assert_eq!(bytes.len(), 2 + (1 + 8) + (1 + 6) + (1 + 6));
    let longest = "ü".repeat(30);
    let bank = BankCode::new(999, &"X".repeat(30)).unwrap();
    let long = AccessId::new(bank, UserId::new(&longest).unwrap(), Some(CustomerId::new(&longest).unwrap()));
    assert_eq!(long.to_bytes().len(), AccessId::MAX_BYTES);
    assert_eq!(AccessId::from_bytes(&long.to_bytes()).unwrap(), long);
    for len in 0..bytes.len() {
        assert!(AccessId::from_bytes(&bytes[..len]).is_err(), "{len}");
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(AccessId::from_bytes(&trailing).is_err());
    // Values are validated again: a control character is no user id.
    assert!(AccessId::from_bytes(b"\x01\x18\x01x\x01\n\x01c").is_err());
}

#[test]
fn product_versions_are_at_most_five_characters() {
    let id = || ProductId::new("X").unwrap();
    assert!(Product::new(id(), "0.1.0").is_ok());
    assert_eq!(Product::new(id(), "0.10.0").unwrap_err().reason(), InvalidReason::TooLong { max: 5 });
    assert_eq!(Product::new(id(), "").unwrap_err().reason(), InvalidReason::Empty);
    assert_eq!(Product::new(id(), "1\n").unwrap_err().reason(), InvalidReason::InvalidCharacter);
}

/// The application's registration number is not public: no `Debug` of the
/// types that hold it shows it, like a PIN.
#[test]
fn the_product_registration_never_shows_in_debug() {
    const REGISTRATION: &str = "0123456789ABCDEF";
    let setup = builder().product(product()).build().unwrap();
    let shown = [
        format!("{:?}", product().id()),
        format!("{:#?}", product()),
        format!("{:?}", builder().product(product())),
        format!("{setup:?}"),
        format!("{:#?}", setup.clone()),
    ];
    for text in shown {
        assert!(!text.contains(REGISTRATION), "{text}");
        assert!(text.contains("ProductId(<redacted>)"), "{text}");
    }
    // The version is no secret.
    assert!(format!("{:?}", product()).contains("\"1.0\""));
}

/// An invalid registration number is refused without being repeated.
#[test]
fn a_refused_product_registration_is_not_repeated_in_the_error() {
    for refused in ["SECRET-REGISTRATION-NUMBER-TOO-LONG", " SECRETREG", "SECRET\nREG", "SECRET€REG"] {
        let error = ProductId::new(refused).unwrap_err();

        for text in [error.to_string(), format!("{error:?}")] {
            assert!(!text.contains("SECRET") && !text.contains("REG"), "{text}");
        }
    }
    assert_eq!(builder().build().unwrap_err().to_string(), "the application's product registration is missing");
}
