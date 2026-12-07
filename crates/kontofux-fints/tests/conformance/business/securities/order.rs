//! [Messages C.4.1.2.3] Wertpapierorder: HKWPO, HIWPO and HIWPOS in
//! version 5, with "Referenz auf wichtige Informationen", "Wichtige
//! Informationen" (DEG version 2), "Zielmarktdaten" (DEG version 1) and
//! "Parameter Wertpapierorder" (DEG version 4) [Messages D].

use kontofux_fints::v3::segment::business::securities::order::{
    ClearingAccountRule, FloorValidity, Hiwpo, HiwpoV5, Hiwpos, HiwposV5, Hkwpo, HkwpoV5, OrderParameters, Region,
};
use kontofux_fints::v3::segment::business::securities::{
    InformationKind, InformationReference, OrderStatus, TargetMarket, TargetMarketRecord,
};
use kontofux_fints::v3::segment::element::Txt;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{Family, Role, Segment};

use super::{DEPOT, MT502, assert_padded_status, depot, important_information, information_ref};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, binary, bytes, date, eur, kti, segment_row};
use crate::segments::{malformed, missing};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encodes, assert_round_trip, num};

/// The first submission: depot and MT 502, nothing else.
fn first() -> HkwpoV5 {
    HkwpoV5 {
        depot: depot(),
        order_id: None,
        order_number: None,
        order: Some(bytes(MT502)),
        clearing_account: None,
        priips_id: None,
        kid_link: None,
        kid_version: None,
        max_entries: None,
        touchdown: None,
        information: Vec::new(),
    }
}

fn wire(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwpoV5>(), "HKWPO", 5, Role::Request),
        (segment_row::<HiwpoV5>(), "HIWPO", 5, Role::Response),
        (segment_row::<HiwposV5>(), "HIWPOS", 5, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn the_first_submission_carries_the_mt502_without_identifiers() {
    // [Messages C.4.1.2.3] "Beim erstmaligen Senden der Wertpapierorder
    // bleibt das Feld [Auftragsidentifikation] leer"; Wertpapierorder bin O.
    let bytes = wire(&[b"HKWPO:3:5+", DEPOT.as_bytes(), b"+++", &binary(MT502), b"'"]);
    assert_encodes(&first(), 3, None, &bytes);
    assert_decodes(&bytes, &first());
}

#[test]
fn a_confirmation_names_the_order_and_may_omit_the_mt502() {
    // [Messages C.4.1.2.3] "Beim Wert „N“ kann das Feld bei der Bestätigung
    // leer bleiben. Das DE „Auftragsidentifikation“ oder das DE
    // „Ordernummer“ muss in diesem Fall gefüllt sein."
    let confirmation =
        HkwpoV5 { order_id: Some(an("ORDER-0001")), order_number: Some(an("4711")), order: None, ..first() };
    let bytes = b"HKWPO:3:5+9900000001::280:12345678+ORDER-0001+4711'";
    assert_encodes(&confirmation, 3, None, bytes);
    assert_decodes(bytes, &confirmation);
}

#[test]
fn the_order_names_clearing_account_kid_and_the_information_seen() {
    // [Messages C.4.1.2.3] Verrechnungskonto kti, PRIIPs-Identifikation,
    // Link KID/wAI (txt, the ':' escaped [Formals H.1.3]), its version, and
    // up to 99 "Referenz auf wichtige Informationen".
    let special = InformationReference {
        kind: InformationKind::Special,
        category: Some(an("Optionsscheine")),
        date: date(2026, 11, 15),
        version: num(1),
    };
    let full = HkwpoV5 {
        clearing_account: Some(kti()),
        priips_id: Some(an("PRIIP-0001")),
        kid_link: Some(Txt::new("https://kid.example.invalid/DE000TEST001").unwrap()),
        kid_version: Some(an("3")),
        information: vec![information_ref(), special],
        ..first()
    };
    let bytes = wire(&[
        b"HKWPO:3:5+",
        DEPOT.as_bytes(),
        b"+++",
        &binary(MT502),
        b"+DE89370400440532013000:TESTDEFFXXX+PRIIP-0001+https?://kid.example.invalid/DE000TEST001+3+++\
1::20261201:4+2:Optionsscheine:20261115:1'",
    ]);
    assert_encodes(&full, 3, None, &bytes);
    assert_decodes(&bytes, &full);
}

#[test]
fn hkwpo_table() {
    // Depot ktv M; Referenzart of the information code 1 (1, 2); Datum M;
    // Versionsnummer num ..3.
    missing::<HkwpoV5>(&[
        (b"HKWPO:3:5'", "depot"),
        (b"HKWPO:3:5+9900000001::280:12345678+++++++++++1::20261201'", "information"),
    ]);
    malformed::<HkwpoV5>(&[
        (b"HKWPO:3:5+9900000001::280:12345678+++++++++++3::20261201:4'", "information"),
        (b"HKWPO:3:5+9900000001::280:12345678+++++++++++1::20261201:1000'", "information"),
        (b"HKWPO:3:5+9900000001::280:12345678++++++++0'", "max_entries"),
    ]);
}

#[test]
fn hiwpo_confirms_with_identifiers_and_state() {
    // [Messages C.4.1.2.3] Erneutes Senden erforderlich jn M,
    // Auftragsidentifikation, Ordernummer, Ordernummer Splitting,
    // Wertpapierorderstatus code ..2 (0 to 11).
    let accepted = HiwpoV5 {
        resend_required: false,
        order_id: Some(an("ORDER-0001")),
        order_number: Some(an("4711")),
        split_order_number: None,
        status: Some(OrderStatus::Accepted),
        information: None,
        execution_notice: None,
        settlement: None,
        ex_ante_costs: None,
        target_market: None,
        important_information: Vec::new(),
    };
    let bytes = b"HIWPO:4:5:3+N+ORDER-0001+4711++2'";
    assert_decodes(bytes, &accepted);
    assert_encodes(&accepted, 4, Some(3), bytes);
}

#[test]
fn hiwpo_asks_for_a_resubmission_with_new_important_information() {
    // [Messages C.4 "Angemessenheit"]: "Einstellen des Wertes ‚J’ im Feld
    // ‚Erneutes Senden erforderlich’, der Beschreibung des Mangels in dem
    // Feld „Auftragsbezogene Informationen“ und einer Auftragsidentifikation".
    let held = HiwpoV5 {
        resend_required: true,
        order_id: Some(an("ORDER-0001")),
        order_number: None,
        split_order_number: None,
        status: None,
        information: Some(Txt::new("Bitte lesen Sie die Hinweise.").unwrap()),
        execution_notice: None,
        settlement: None,
        ex_ante_costs: None,
        target_market: None,
        important_information: vec![important_information()],
    };
    let bytes =
        b"HIWPO:4:5:3+J+ORDER-0001++++Bitte lesen Sie die Hinweise.+++++1::20261201:4:Bitte beachten Sie die Risikohinweise.'";
    assert_decodes(bytes, &held);
    assert_encodes(&held, 4, Some(3), bytes);
}

#[test]
fn hiwpo_carries_notices_costs_and_target_market() {
    // [Messages C.4.1.2.3] Ausführungsanzeige (MT 513), Wertpapierabrechnung
    // (MT 515), Ex-Ante Offenlegung PDF, all bin; Zielmarktdaten with up to
    // 30 "Datensatz Zielmarkt" [Messages D].
    let (notice, settlement, pdf) =
        (b":20C::SEME//513'X".as_slice(), b":20C::SEME//515+Y".as_slice(), b"%PDF-1.7".as_slice());
    let settled = HiwpoV5 {
        resend_required: false,
        order_id: Some(an("ORDER-0001")),
        order_number: Some(an("4711")),
        split_order_number: Some(an("4711-1")),
        status: Some(OrderStatus::Settled),
        information: None,
        execution_notice: Some(bytes(notice)),
        settlement: Some(bytes(settlement)),
        ex_ante_costs: Some(bytes(pdf)),
        target_market: Some(TargetMarket(vec![
            TargetMarketRecord { criterion: an("Kundenkategorie"), positive: Some(an("Privatkunde")), negative: None },
            TargetMarketRecord {
                criterion: an("Anlageziel"),
                positive: Some(an("Vermoegensaufbau")),
                negative: Some(an("Spekulation")),
            },
        ])),
        important_information: Vec::new(),
    };
    let bytes = wire(&[
        b"HIWPO:4:5:3+N+ORDER-0001+4711+4711-1+8++",
        &binary(notice),
        b"+",
        &binary(settlement),
        b"+",
        &binary(pdf),
        b"+Kundenkategorie:Privatkunde::Anlageziel:Vermoegensaufbau:Spekulation'",
    ]);
    assert_decodes(&bytes, &settled);
    assert_encodes(&settled, 4, Some(3), &bytes);
    assert_round_trip::<HiwpoV5>(&bytes);
}

#[test]
fn hiwpo_table() {
    // Erneutes Senden erforderlich jn M; the order state of element version
    // 2 ends at 11 for HIWPO, but the list of version 3 is read (tolerant).
    // "Wertpapierhinweis" is M in "Wichtige Informationen" [Messages D].
    missing::<HiwpoV5>(&[
        (b"HIWPO:4:5:3'", "resend_required"),
        (b"HIWPO:4:5:3+N+++++++++++1::20261201:4'", "important_information"),
    ]);
    malformed::<HiwpoV5>(&[(b"HIWPO:4:5:3+X'", "resend_required"), (b"HIWPO:4:5:3+N++++18'", "status")]);
}

#[test]
fn hiwpo_reads_an_order_state_padded_with_a_leading_zero() {
    // [Messages D] Wertpapierorderstatus `code ..2` with the values 0 to 11:
    // "01" is not one of them, but cannot mean anything but 1. Refused in
    // `Strict` mode, read as 1 with the deviation in `Tolerant` mode
    // [ARCHITECTURE §14.1].
    let bytes = b"HIWPO:4:5:3+N+ORDER-0001+4711++01'";
    assert_padded_status::<HiwpoV5>(bytes, |segment| segment.status, Some(OrderStatus::Recorded));
}

#[test]
fn hiwpos_names_the_order_rules() {
    // [Messages D "Parameter Wertpapierorder", group version 4]: Region,
    // Wichtige Informationen verpflichtend, Abweichendes Verrechnungskonto
    // erlaubt (0 to 8), Verrechnungskonto verpflichtend, Telefonnummer
    // verpflichtend, Zulässige Börsenplätze, Gültigkeitsdauer XETRA and
    // Parkett, Maximal zulässiger Auftragswert, Zulässige Limitarten,
    // Orderarten, Zeitlimits, Eingabe Anzahl Einträge erlaubt, base64 kodiert.
    let parameters = OrderParameters {
        region: Region::Domestic,
        information_mandatory: true,
        clearing_account_rule: ClearingAccountRule::BuyInternalSellInternal,
        clearing_account_mandatory: false,
        phone_mandatory: false,
        exchanges: Some(an("XETR;XFRA")),
        xetra_validity_days: Some(num(90)),
        floor_validity: Some(FloorValidity::YearEnd),
        max_order_value: Some(eur(100_000, 0)),
        limit_kinds: an("LMTO;MAKT;STOP"),
        order_kinds: Some(an("ORDB")),
        time_limits: an("GDAY;GTMO"),
        max_entries_allowed: true,
        base64: false,
    };
    let expected =
        HiwposV5 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    let bytes = b"HIWPOS:14:5:4+1+1+0+1:J:4:N:N:XETR;XFRA:90:4:100000,:EUR:LMTO;MAKT;STOP:ORDB:GDAY;GTMO:J:N'";
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 14, Some(4), bytes);
    let minimal = b"HIWPOS:14:5:4+1+1+0+0:N:0:N:N::::::MAKT;LMTO::GDAY:N:N'";
    assert_round_trip::<HiwposV5>(minimal);
}

#[test]
fn hiwpos_table() {
    // Region 0 to 2, Abweichendes Verrechnungskonto erlaubt 0 to 8,
    // Gültigkeitsdauer Parkett 1 to 5; Zulässige Limitarten and Zeitlimits M.
    malformed::<HiwposV5>(&[
        (b"HIWPOS:14:5:4+1+1+0+3:N:0:N:N::::::MAKT::GDAY:N:N'", "parameters"),
        (b"HIWPOS:14:5:4+1+1+0+0:N:9:N:N::::::MAKT::GDAY:N:N'", "parameters"),
        (b"HIWPOS:14:5:4+1+1+0+0:N:0:N:N:::6:::MAKT::GDAY:N:N'", "parameters"),
    ]);
    missing::<HiwposV5>(&[
        (b"HIWPOS:14:5:4+1+1+0+0:N:0:N:N::::::::GDAY:N:N'", "parameters"),
        (b"HIWPOS:14:5:4+1+1+0+0:N:0:N:N::::::MAKT::GDAY:N'", "parameters"),
    ]);
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwpoV5 {
            depot: generated::ktv(generator),
            order_id: optional(generator, generated::an),
            order_number: optional(generator, generated::an),
            order: optional(generator, |generator| generated::bytes(generator, 400)),
            clearing_account: optional(generator, generated::kti),
            priips_id: optional(generator, generated::an),
            kid_link: None,
            kid_version: optional(generator, generated::an),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
            information: if generator.one_in(2) { vec![information_ref()] } else { Vec::new() },
        };
        assert_value_round_trip(&request, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E] WPO 3, 4, 5: version 5 is implemented.
    assert_eq!((Hkwpo::ID, Hkwpo::IMPLEMENTED), (HkwpoV5::ID, [5].as_slice()));
    assert_eq!((Hiwpo::ID, Hiwpo::IMPLEMENTED), (HiwpoV5::ID, [5].as_slice()));
    assert_eq!((Hiwpos::ID, Hiwpos::IMPLEMENTED), (HiwposV5::ID, [5].as_slice()));
}
