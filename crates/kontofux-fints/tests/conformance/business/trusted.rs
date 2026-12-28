//! [Messages C.11.4] the user's trusted payees: the list (HKPWB, HIPWB,
//! HIPWBS), adding (HKPWE, HIPWE, HIPWES), changing (HKPWA, HIPWAS), each
//! versions 1 and 2, and deleting (HKPWL, HIPWLS), version 1.

use kontofux_fints::compat::{Conformance, DeviationKind, Deviations};
use kontofux_fints::v3::segment::business::trusted::{
    ChangeEntryParameters, DeleteEntryParameters, Hipwas, HipwasV1, HipwasV2, Hipwb, HipwbV1, HipwbV2, Hipwbs,
    HipwbsV1, HipwbsV2, Hipwe, HipweV1, HipweV2, Hipwes, HipwesV1, HipwesV2, Hipwls, HipwlsV1, Hkpwa, HkpwaV1, HkpwaV2,
    Hkpwb, HkpwbV1, HkpwbV2, Hkpwe, HkpweV1, HkpweV2, Hkpwl, HkpwlV1, ListEntriesParameters, OwnAccountParameters,
    TrustedAccount,
};
use kontofux_fints::v3::segment::element::An;
use kontofux_fints::v3::segment::group::Kti;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{DecodeCx, EncodeError, Family, Role, Segment, codec};

use crate::business::values::generated::{self, optional};
use crate::business::values::{PAYEE_BIC, PAYEE_IBAN, assert_value_round_trip, bic, iban, kti, segment_row, touchdown};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

const ACCOUNT: &str = "DE89370400440532013000:TESTDEFFXXX";
const PAYEE: &str = "DE02120300000000202051:PAYEDEFFXXX";

fn an<const N: usize>(text: &str) -> An<N> {
    An::new(text).unwrap()
}

fn payee() -> TrustedAccount {
    TrustedAccount { iban: iban(PAYEE_IBAN), bic: None }
}

fn listed_payee() -> Kti {
    Kti { iban: Some(iban(PAYEE_IBAN)), bic: Some(bic(PAYEE_BIC)), number: None, subaccount: None, bank: None }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkpwbV1>(), "HKPWB", 1, Role::Request),
        (segment_row::<HkpwbV2>(), "HKPWB", 2, Role::Request),
        (segment_row::<HipwbV1>(), "HIPWB", 1, Role::Response),
        (segment_row::<HipwbV2>(), "HIPWB", 2, Role::Response),
        (segment_row::<HipwbsV1>(), "HIPWBS", 1, Role::Parameter),
        (segment_row::<HipwbsV2>(), "HIPWBS", 2, Role::Parameter),
        (segment_row::<HkpweV1>(), "HKPWE", 1, Role::Request),
        (segment_row::<HkpweV2>(), "HKPWE", 2, Role::Request),
        (segment_row::<HipweV1>(), "HIPWE", 1, Role::Response),
        (segment_row::<HipweV2>(), "HIPWE", 2, Role::Response),
        (segment_row::<HipwesV1>(), "HIPWES", 1, Role::Parameter),
        (segment_row::<HipwesV2>(), "HIPWES", 2, Role::Parameter),
        (segment_row::<HkpwaV1>(), "HKPWA", 1, Role::Request),
        (segment_row::<HkpwaV2>(), "HKPWA", 2, Role::Request),
        (segment_row::<HipwasV1>(), "HIPWAS", 1, Role::Parameter),
        (segment_row::<HipwasV2>(), "HIPWAS", 2, Role::Parameter),
        (segment_row::<HkpwlV1>(), "HKPWL", 1, Role::Request),
        (segment_row::<HipwlsV1>(), "HIPWLS", 1, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn hkpwb_names_an_account_only_where_it_is_wanted() {
    // [Messages C.11.4.3] kti C, Maximale Anzahl Einträge num ..4 C > 0,
    // Aufsetzpunkt an ..35 C.
    let bare = HkpwbV2 { account: None, max_entries: None, touchdown: None };
    assert_encodes(&bare, 3, None, b"HKPWB:3:2'");
    assert_decodes(b"HKPWB:3:2'", &bare);
    let next = HkpwbV2 { touchdown: Some(touchdown("TD0001")), ..bare.clone() };
    assert_encodes(&next, 3, None, b"HKPWB:3:2+++TD0001'");
    let first = HkpwbV1 { account: Some(kti()), max_entries: None, touchdown: None };
    assert_encodes(&first, 3, None, format!("HKPWB:3:1+{ACCOUNT}'").as_bytes());
    assert_round_trip::<HkpwbV1>(format!("HKPWB:3:1+{ACCOUNT}+50+TD0001'").as_bytes());
    malformed::<HkpwbV2>(&[(b"HKPWB:3:2++0'", "max_entries")]);
    assert_encode_fails(&HkpwbV2 { max_entries: Some(num(0)), ..bare }, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hipwb_describes_one_entry() {
    // [Messages C.11.4.3.1] everything but the id is optional.
    let id_only = HipwbV1 { id: an("PWB-0001"), entry_name: None, payee_name: None, payee_account: None };
    assert_encodes(&id_only, 4, Some(3), b"HIPWB:4:1:3+PWB-0001'");
    assert_decodes(b"HIPWB:4:1:3+PWB-0001'", &id_only);
    // [Messages C.11.4.3.2] everything is mandatory.
    let entry = HipwbV2 {
        id: an("PWB-0001"),
        entry_name: Some(an("Miete")),
        payee_name: Some(an("Max Vermieter")),
        payee_account: Some(listed_payee()),
    };
    let wire = format!("HIPWB:4:2:3+PWB-0001+Miete+Max Vermieter+{PAYEE}'");
    assert_encodes(&entry, 4, Some(3), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &entry);

    missing::<HipwbV2>(&[(b"HIPWB:4:2:3++Miete+Max Vermieter'", "id")]);
    too_long::<HipwbV2>(format!("HIPWB:4:2:3+{}+Miete+Max Vermieter+{PAYEE}'", "I".repeat(100)).as_bytes());
    too_long::<HipwbV2>(format!("HIPWB:4:2:3+PWB-0001+{}+Max Vermieter+{PAYEE}'", "N".repeat(71)).as_bytes());
    // An entry that lacks something is still one payments may go to without
    // a TAN: it is read, with a deviation.
    let mut deviations = Deviations::new();
    let cx = &mut DecodeCx::new(Conformance::Tolerant, &mut deviations);
    let read = codec::from_bytes::<HipwbV2>(b"HIPWB:4:2:3+PWB-0001++Max Vermieter'", cx).unwrap().segment;
    assert_eq!((read.entry_name, read.payee_account), (None, None));
    assert!(deviations.as_slice().iter().any(|seen| seen.kind() == DeviationKind::MissingMandatory));
}

#[test]
fn hkpwe_describes_the_payee_and_hipwe_returns_the_id() {
    // [Messages C.11.4.1] kti C, two names an ..70 M, kti M: "IBAN und bei
    // Nicht-Verbrauchern auch BIC".
    let order =
        HkpweV2 { account: None, entry_name: an("Miete"), payee_name: an("Max Vermieter"), payee_account: payee() };
    let wire = format!("HKPWE:3:2++Miete+Max Vermieter+{PAYEE_IBAN}'");
    assert_encodes(&order, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &order);
    let first = HkpweV1 {
        account: Some(kti()),
        entry_name: an("Miete"),
        payee_name: an("Max Vermieter"),
        payee_account: TrustedAccount { bic: Some(bic(PAYEE_BIC)), ..payee() },
    };
    assert_encodes(&first, 3, None, format!("HKPWE:3:1+{ACCOUNT}+Miete+Max Vermieter+{PAYEE}'").as_bytes());
    missing::<HkpweV2>(&[
        (format!("HKPWE:3:2+++Max Vermieter+{PAYEE_IBAN}'").as_bytes(), "entry_name"),
        (format!("HKPWE:3:2++Miete++{PAYEE_IBAN}'").as_bytes(), "payee_name"),
        (b"HKPWE:3:2++Miete+Max Vermieter'", "payee_account"),
    ]);

    assert_encodes(&HipweV2 { id: Some(an("PWB-0002")) }, 5, Some(3), b"HIPWE:5:2:3+PWB-0002'");
    assert_decodes(b"HIPWE:5:2:3+PWB-0002'", &HipweV2 { id: Some(an("PWB-0002")) });
    assert_decodes(b"HIPWE:5:1:3'", &HipweV1 { id: None });
}

#[test]
fn hkpwa_names_the_entry_and_what_it_becomes() {
    // [Messages C.11.4.2] kti C, Technische Kennung M, three elements that
    // depend on the version and the BPD.
    let names = HkpwaV2 {
        account: None,
        id: an("PWB-0001"),
        entry_name: Some(an("Miete")),
        payee_name: Some(an("Max Vermieter")),
        payee_account: None,
    };
    assert_encodes(&names, 3, None, b"HKPWA:3:2++PWB-0001+Miete+Max Vermieter'");
    assert_decodes(b"HKPWA:3:2++PWB-0001+Miete+Max Vermieter'", &names);
    let account_only = HkpwaV1 {
        account: Some(kti()),
        id: an("PWB-0001"),
        entry_name: None,
        payee_name: None,
        payee_account: Some(payee()),
    };
    let wire = format!("HKPWA:3:1+{ACCOUNT}+PWB-0001+++{PAYEE_IBAN}'");
    assert_encodes(&account_only, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &account_only);
    missing::<HkpwaV2>(&[(b"HKPWA:3:2+++Miete'", "id")]);
}

#[test]
fn hkpwl_names_the_entry_to_delete() {
    // [Messages C.11.4.4] as HKPWA, then "Alle Einträge" jn C.
    let by_id = HkpwlV1 {
        account: None,
        id: an("PWB-0001"),
        entry_name: None,
        payee_name: None,
        payee_account: None,
        all_entries: None,
    };
    assert_encodes(&by_id, 3, None, b"HKPWL:3:1++PWB-0001'");
    assert_decodes(b"HKPWL:3:1++PWB-0001'", &by_id);
    let one = HkpwlV1 { all_entries: Some(false), ..by_id.clone() };
    assert_encodes(&one, 3, None, b"HKPWL:3:1++PWB-0001++++N'");
    let complete = HkpwlV1 {
        entry_name: Some(an("Miete")),
        payee_name: Some(an("Max Vermieter")),
        payee_account: Some(payee()),
        ..by_id
    };
    let wire = format!("HKPWL:3:1++PWB-0001+Miete+Max Vermieter+{PAYEE_IBAN}'");
    assert_encodes(&complete, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &complete);
    missing::<HkpwlV1>(&[(b"HKPWL:3:1'", "id")]);
    malformed::<HkpwlV1>(&[(b"HKPWL:3:1++PWB-0001++++X'", "all_entries")]);
}

#[test]
fn the_parameters_of_the_four_transactions() {
    // [Messages D] in the order of the tables; the group is optional in
    // version 1 of HIPWES and HIPWAS.
    let (max_orders, min_signatures, security_class) = (num(1), num(1), SecurityClass::None);
    let own = |own_account_required| OwnAccountParameters { own_account_required };
    let add = HipwesV2 { max_orders, min_signatures, security_class, parameters: own(Some(false)) };
    assert_encodes(&add, 7, Some(3), b"HIPWES:7:2:3+1+1+0+N'");
    assert_decodes(b"HIPWES:7:2:3+1+1+0+N'", &add);
    let silent = HipwesV1 { max_orders, min_signatures, security_class, parameters: own(None) };
    assert_decodes(b"HIPWES:7:1:3+1+1+0'", &silent);
    let first = HipwasV1 { max_orders, min_signatures, security_class, parameters: own(Some(true)) };
    assert_decodes(b"HIPWAS:7:1:3+1+1+0+J'", &first);

    let parameters = ChangeEntryParameters {
        own_account_required: false,
        entry_name_changeable: true,
        payee_name_changeable: true,
        account_changeable: false,
    };
    let change = HipwasV2 { max_orders, min_signatures, security_class, parameters };
    assert_encodes(&change, 7, Some(3), b"HIPWAS:7:2:3+1+1+0+N:J:J:N'");
    assert_decodes(b"HIPWAS:7:2:3+1+1+0+N:J:J:N'", &change);
    missing::<HipwasV2>(&[(b"HIPWAS:7:2:3+1+1+0+N:J:J'", "parameters")]);

    let parameters = ListEntriesParameters { own_account_required: true, max_entries_allowed: false };
    let list = HipwbsV2 { max_orders, min_signatures, security_class, parameters };
    assert_encodes(&list, 7, Some(3), b"HIPWBS:7:2:3+1+1+0+J:N'");
    assert_decodes(b"HIPWBS:7:1:3+1+1+0+J:N'", &HipwbsV1 { max_orders, min_signatures, security_class, parameters });

    let parameters =
        DeleteEntryParameters { own_account_required: false, entry_data_required: true, delete_all_allowed: false };
    let delete = HipwlsV1 { max_orders, min_signatures, security_class, parameters };
    assert_encodes(&delete, 7, Some(3), b"HIPWLS:7:1:3+1+1+0+N:J:N'");
    assert_decodes(b"HIPWLS:7:1:3+1+1+0+N:J:N'", &delete);
}

#[test]
fn a_trace_never_shows_whom_the_user_trusts() {
    let entry = HipwbV2 {
        id: an("PWB-0001"),
        entry_name: Some(an("Miete")),
        payee_name: Some(an("Max Vermieter")),
        payee_account: Some(listed_payee()),
    };
    let order =
        HkpweV2 { account: None, entry_name: an("Miete"), payee_name: an("Max Vermieter"), payee_account: payee() };
    for shown in [format!("{entry:?}"), format!("{order:?}")] {
        for content in ["Miete", "Vermieter", "DE0212030000"] {
            assert!(!shown.contains(content), "{shown}");
        }
    }
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let trusted = |generator: &mut Generator| TrustedAccount {
            iban: iban(PAYEE_IBAN),
            bic: optional(generator, |_| bic(PAYEE_BIC)),
        };
        let entry = HipwbV2 {
            id: generated::an(generator),
            entry_name: Some(generated::an(generator)),
            payee_name: Some(generated::an(generator)),
            payee_account: Some(generated::kti(generator)),
        };
        assert_value_round_trip(&entry, seed);
        let change = HkpwaV1 {
            account: optional(generator, generated::kti),
            id: generated::an(generator),
            entry_name: optional(generator, generated::an),
            payee_name: optional(generator, generated::an),
            payee_account: optional(generator, trusted),
        };
        assert_value_round_trip(&change, seed);
        let delete = HkpwlV1 {
            account: optional(generator, generated::kti),
            id: generated::an(generator),
            entry_name: optional(generator, generated::an),
            payee_name: optional(generator, generated::an),
            payee_account: optional(generator, trusted),
            all_entries: optional(generator, |generator| generator.one_in(2)),
        };
        assert_value_round_trip(&delete, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1]
    let both = [1, 2].as_slice();
    assert_eq!((Hkpwb::ID, Hkpwb::IMPLEMENTED), (HkpwbV1::ID, both));
    assert_eq!((Hipwb::ID, Hipwb::IMPLEMENTED), (HipwbV1::ID, both));
    assert_eq!((Hipwbs::ID, Hipwbs::IMPLEMENTED), (HipwbsV1::ID, both));
    assert_eq!((Hkpwe::ID, Hkpwe::IMPLEMENTED), (HkpweV1::ID, both));
    assert_eq!((Hipwe::ID, Hipwe::IMPLEMENTED), (HipweV1::ID, both));
    assert_eq!((Hipwes::ID, Hipwes::IMPLEMENTED), (HipwesV1::ID, both));
    assert_eq!((Hkpwa::ID, Hkpwa::IMPLEMENTED), (HkpwaV1::ID, both));
    assert_eq!((Hipwas::ID, Hipwas::IMPLEMENTED), (HipwasV1::ID, both));
    assert_eq!((Hkpwl::ID, Hkpwl::IMPLEMENTED), (HkpwlV1::ID, [1].as_slice()));
    assert_eq!((Hipwls::ID, Hipwls::IMPLEMENTED), (HipwlsV1::ID, [1].as_slice()));
}
