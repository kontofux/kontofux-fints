//! [Messages C.10.2.8.2] SEPA-Übertrag: the accounts the bank keeps as
//! recipients (HKCUB, HICUB, HICUBS) and the transfer to one of them (HKCUM,
//! HICUMS), all version 1. The transfer is answered without a data segment.

use kontofux_fints::v3::segment::business::internal::{
    Hicub, HicubV1, Hicubs, HicubsV1, Hicums, HicumsV1, Hkcub, HkcubV1, Hkcum, HkcumV1, InternalTransferParameters,
    RecipientDetails, RecipientListParameters,
};
use kontofux_fints::v3::segment::element::An;
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::values::generated::{self, optional};
use super::values::{
    BIC, PAIN_001, PAYEE_IBAN, assert_value_round_trip, bic, descriptor, iban, kti, pain, segment_row, touchdown,
};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

const ACCOUNT: &str = "DE89370400440532013000:TESTDEFFXXX";

fn an<const N: usize>(text: &str) -> An<N> {
    An::new(text).unwrap()
}

fn recipient() -> RecipientDetails {
    RecipientDetails {
        account: Kti { iban: Some(iban(PAYEE_IBAN)), ..kti() },
        name: Some(an("Erika Mustermann")),
        name_2: None,
        account_kind: Some(num(10)),
        product_name: Some(an("Tagesgeld")),
    }
}

fn hicums(purpose_codes: Option<&str>, formats: Vec<kontofux_fints::types::SepaDescriptor>) -> HicumsV1 {
    HicumsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: InternalTransferParameters { purpose_codes: purpose_codes.map(an), formats },
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkcubV1>(), "HKCUB", Role::Request),
        (segment_row::<HicubV1>(), "HICUB", Role::Response),
        (segment_row::<HicubsV1>(), "HICUBS", Role::Parameter),
        (segment_row::<HkcumV1>(), "HKCUM", Role::Request),
        (segment_row::<HicumsV1>(), "HICUMS", Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, 1, expected_role));
    }
}

#[test]
fn hkcub_asks_for_the_recipients_of_one_account() {
    // [Messages C.10.2.8.2.1] Kontoverbindung international kti M, Maximale
    // Anzahl Einträge num ..4 C > 0, Aufsetzpunkt an ..35 C.
    let first = HkcubV1 { account: kti(), max_entries: None, touchdown: None };
    let wire = format!("HKCUB:3:1+{ACCOUNT}'");
    assert_encodes(&first, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &first);
    let next = HkcubV1 { touchdown: Some(touchdown("TD0001")), ..first.clone() };
    assert_encodes(&next, 3, None, format!("HKCUB:3:1+{ACCOUNT}++TD0001'").as_bytes());
    assert_round_trip::<HkcubV1>(format!("HKCUB:3:1+{ACCOUNT}+50+TD0001'").as_bytes());

    missing::<HkcubV1>(&[(b"HKCUB:3:1'", "account"), (b"HKCUB:3:1++50'", "account")]);
    malformed::<HkcubV1>(&[(format!("HKCUB:3:1+{ACCOUNT}+0'").as_bytes(), "max_entries")]);
    too_long::<HkcubV1>(format!("HKCUB:3:1+{ACCOUNT}++{}'", "T".repeat(36)).as_bytes());
    assert_encode_fails(&HkcubV1 { max_entries: Some(num(0)), ..first }, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hicub_lists_every_recipient_in_one_segment() {
    // [Messages C.10.2.8.2.1] "Anzahl: 1"; [Messages D "Angaben zu
    // Empfängerkonten"] kti, Name 1, Name 2, Kontoart, Kontoproduktbezeichnung:
    // the kti nested in the group keeps its six positions [Formals H.1.2].
    let second = RecipientDetails {
        account: Kti { iban: Some(iban("DE79000000001234567890")), bic: Some(bic(BIC)), ..kti() },
        name: Some(an("Max Mustermann")),
        name_2: Some(an("Erika Mustermann")),
        account_kind: None,
        product_name: None,
    };
    let expected = HicubV1 { account: kti(), recipients: vec![recipient(), second] };
    let wire = format!(
        "HICUB:4:1:3+{ACCOUNT}+{PAYEE_IBAN}:{BIC}:::::Erika Mustermann::10:Tagesgeld\
         +DE79000000001234567890:{BIC}:::::Max Mustermann:Erika Mustermann'"
    );
    assert_encodes(&expected, 4, Some(3), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &expected);

    missing::<HicubV1>(&[(b"HICUB:4:1:3'", "account")]);
    malformed::<HicubV1>(&[(format!("HICUB:4:1:3+{ACCOUNT}+{PAYEE_IBAN}:{BIC}:::::N::XX'").as_bytes(), "recipients")]);
    too_long::<HicubV1>(format!("HICUB:4:1:3+{ACCOUNT}+{PAYEE_IBAN}:{BIC}:::::{}'", "N".repeat(36)).as_bytes());
    // A segment without a recipient reads as an empty list.
    assert_decodes(format!("HICUB:4:1:3+{ACCOUNT}'").as_bytes(), &HicubV1 { recipients: Vec::new(), ..expected });
}

#[test]
fn hkcum_carries_the_document_like_a_single_transfer() {
    // [Messages C.10.2.8.2.2] kti, SEPA Descriptor an ..256, SEPA pain
    // message bin, all M.
    let order = HkcumV1 { account: kti(), descriptor: descriptor(PAIN_001), document: pain() };
    let schema = "urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09";
    let wire = format!("HKCUM:3:1+{ACCOUNT}+{schema}+@47@<Document><Ustrd>A+B:C?D'E@F</Ustrd></Document>'");
    assert_encodes(&order, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &order);
    missing::<HkcumV1>(&[
        (format!("HKCUM:3:1++{schema}+@1@x'").as_bytes(), "account"),
        (format!("HKCUM:3:1+{ACCOUNT}++@1@x'").as_bytes(), "descriptor"),
        (format!("HKCUM:3:1+{ACCOUNT}+{schema}'").as_bytes(), "document"),
    ]);
    malformed::<HkcumV1>(&[(format!("HKCUM:3:1+{ACCOUNT}+{schema}+text'").as_bytes(), "document")]);
}

#[test]
fn the_parameters_of_both_transactions() {
    // [Messages D "Parameter Empfängerkontenbestand anfordern"] one jn M;
    // ["Parameter SEPA-Überweisung auf ein Empfängerkonto"] Zulässige
    // Purpose Codes an ..4096 M, Unterstützte SEPA-Datenformate an ..256 O ..9.
    let hicubs = HicubsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: RecipientListParameters { max_entries_allowed: true },
    };
    assert_encodes(&hicubs, 11, Some(4), b"HICUBS:11:1:4+1+1+0+J'");
    assert_decodes(b"HICUBS:11:1:4+1+1+0+J'", &hicubs);
    missing::<HicubsV1>(&[(b"HICUBS:11:1:4+1+1+0'", "parameters")]);
    malformed::<HicubsV1>(&[(b"HICUBS:11:1:4+1+1+0+X'", "parameters")]);

    let own = hicums(Some("CASH;INTC"), vec![descriptor(PAIN_001)]);
    let wire = b"HICUMS:12:1:4+1+1+0+CASH;INTC:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09'";
    assert_encodes(&own, 12, Some(4), wire);
    assert_decodes(wire, &own);
    let none = hicums(None, Vec::new());
    assert_encode_fails(&none, EncodeError::Missing { field: "parameters" });
}

#[test]
fn hicums_without_purpose_codes_is_read_with_a_deviation() {
    // A bank that restricts no purpose code: the element is mandatory, but
    // its absence must not cost the user the transaction.
    use kontofux_fints::compat::{Conformance, DeviationKind, Deviations};
    use kontofux_fints::v3::segment::{DecodeCx, codec};

    let wire = b"HICUMS:12:1:4+1+1+0+:urn?:iso?:std?:iso?:20022?:tech?:xsd?:pain.001.001.09'";
    let mut deviations = Deviations::new();
    let cx = &mut DecodeCx::new(Conformance::Tolerant, &mut deviations);
    let read = codec::from_bytes::<HicumsV1>(wire, cx).unwrap().segment;
    assert_eq!(read, hicums(None, vec![descriptor(PAIN_001)]));
    assert!(deviations.as_slice().iter().any(|seen| seen.kind() == DeviationKind::MissingMandatory));
}

#[test]
fn a_trace_never_shows_accounts_or_names() {
    let list = format!("{:?}", HicubV1 { account: kti(), recipients: vec![recipient()] });
    for content in ["Erika", "Tagesgeld", PAYEE_IBAN, "DE8937040044"] {
        assert!(!list.contains(content), "{list}");
    }
    let order = HkcumV1 { account: kti(), descriptor: descriptor(PAIN_001), document: pain() };
    assert!(!format!("{order:?}").contains("Ustrd"));
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkcubV1 {
            account: generated::kti(generator),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let recipients = (0..seed % 4)
            .map(|_| RecipientDetails {
                account: generated::kti(generator),
                name: optional(generator, generated::an),
                name_2: optional(generator, generated::an),
                account_kind: optional(generator, |_| num(seed % 100)),
                product_name: optional(generator, generated::an),
            })
            .collect();
        assert_value_round_trip(&HicubV1 { account: generated::kti(generator), recipients }, seed);
        let order = HkcumV1 {
            account: generated::kti(generator),
            descriptor: descriptor(PAIN_001),
            document: generated::bytes(generator, 600),
        };
        assert_value_round_trip(&order, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] nos. 31, 103, 104, 375, 376: version 1 each.
    assert_eq!((Hkcub::ID, Hkcub::IMPLEMENTED), (HkcubV1::ID, [1].as_slice()));
    assert_eq!((Hicub::ID, Hicub::IMPLEMENTED), (HicubV1::ID, [1].as_slice()));
    assert_eq!((Hicubs::ID, Hicubs::IMPLEMENTED), (HicubsV1::ID, [1].as_slice()));
    assert_eq!((Hkcum::ID, Hkcum::IMPLEMENTED), (HkcumV1::ID, [1].as_slice()));
    assert_eq!((Hicums::ID, Hicums::IMPLEMENTED), (HicumsV1::ID, [1].as_slice()));
}
