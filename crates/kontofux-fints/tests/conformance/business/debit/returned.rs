//! [Messages C.10.2.5.2, C.10.2.5.3] the payer's side of SEPA direct debits:
//! the list of the debits that can be returned (HKDSB, HIDSB, HIDSBS) and the
//! return of one (HKDSW, HIDSWS), all version 1.

use kontofux_fints::v3::segment::business::debit::returned::{
    Hidsb, HidsbV1, Hidsbs, HidsbsV1, Hidsws, HidswsV1, Hkdsb, HkdsbV1, Hkdsw, HkdswV1, ReturnDebitParameters,
    ReturnReasonCode, ReturnableDebitsParameters,
};
use kontofux_fints::v3::segment::element::An;
use kontofux_fints::v3::segment::group::{Btg, Kti, Tsp};
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use crate::business::values::generated::{self, optional};
use crate::business::values::{
    PAYEE_BIC, PAYEE_IBAN, assert_value_round_trip, bic, date, eur, iban, kti, segment_row, time, touchdown,
};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{assert_decodes, assert_encode_fails, assert_encodes, assert_round_trip, num};

const ACCOUNT: &str = "DE89370400440532013000:TESTDEFFXXX";
const CREDITOR: &str = "DE02120300000000202051:PAYEDEFFXXX";

fn an<const N: usize>(text: &str) -> An<N> {
    An::new(text).unwrap()
}

fn creditor() -> Kti {
    Kti { iban: Some(iban(PAYEE_IBAN)), bic: Some(bic(PAYEE_BIC)), number: None, subaccount: None, bank: None }
}

fn hidsb() -> HidsbV1 {
    HidsbV1 {
        account: kti(),
        booked: Tsp { date: date(2026, 11, 30), time: None },
        amount: eur(4990, 2),
        creditor_account: Some(creditor()),
        creditor_name: Some(an("Sportverein Muster")),
        transaction_code: Some(an("NDDT+105")),
        end_to_end_id: Some(an("BEITRAG-11")),
        mandate_id: Some(an("MANDAT-7")),
        creditor_id: Some(an("DE98ZZZ09999999999")),
        purpose: Some(an("Beitrag November")),
        order_id: Some(an("DSB-0001")),
        value_date: Some(date(2026, 11, 30)),
        revoked: false,
        revoked_on: None,
    }
}

/// The canonical `HIDSB` of [`hidsb`]: the `+` inside "Code zur
/// Identifizierung des Geschäfts" is escaped ("muss entwertet werden"
/// [Messages D]).
fn hidsb_wire() -> String {
    format!(
        "HIDSB:4:1:3+{ACCOUNT}+20261130+49,9:EUR+{CREDITOR}+Sportverein Muster+NDDT?+105+BEITRAG-11+MANDAT-7\
         +DE98ZZZ09999999999+Beitrag November+DSB-0001+20261130+N'"
    )
}

fn hkdsw() -> HkdswV1 {
    let listed = hidsb();
    HkdswV1 {
        account: Some(listed.account),
        booked: Some(listed.booked),
        amount: Some(listed.amount),
        creditor_account: listed.creditor_account,
        creditor_name: listed.creditor_name,
        transaction_code: listed.transaction_code,
        end_to_end_id: listed.end_to_end_id,
        mandate_id: listed.mandate_id,
        creditor_id: listed.creditor_id,
        reason: Some(ReturnReasonCode::Disputed),
        purpose: listed.purpose,
        order_id: listed.order_id,
    }
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkdsbV1>(), "HKDSB", Role::Request),
        (segment_row::<HidsbV1>(), "HIDSB", Role::Response),
        (segment_row::<HidsbsV1>(), "HIDSBS", Role::Parameter),
        (segment_row::<HkdswV1>(), "HKDSW", Role::Request),
        (segment_row::<HidswsV1>(), "HIDSWS", Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, 1, expected_role));
    }
}

#[test]
fn hkdsb_asks_for_an_account_and_a_period() {
    // [Messages C.10.2.5.3] kti M, Von/Bis Datum dat C, Maximale Anzahl
    // Einträge num ..4 C > 0, Aufsetzpunkt an ..35 C.
    let all = HkdsbV1 { account: kti(), from: None, until: None, max_entries: None, touchdown: None };
    let wire = format!("HKDSB:3:1+{ACCOUNT}'");
    assert_encodes(&all, 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &all);
    let period = HkdsbV1 { from: Some(date(2026, 11, 1)), until: Some(date(2026, 11, 30)), ..all.clone() };
    assert_encodes(&period, 3, None, format!("HKDSB:3:1+{ACCOUNT}+20261101+20261130'").as_bytes());
    let next = HkdsbV1 { touchdown: Some(touchdown("TD0001")), ..all.clone() };
    assert_encodes(&next, 3, None, format!("HKDSB:3:1+{ACCOUNT}++++TD0001'").as_bytes());
    assert_round_trip::<HkdsbV1>(format!("HKDSB:3:1+{ACCOUNT}+20261101+20261130+50+TD0001'").as_bytes());

    missing::<HkdsbV1>(&[(b"HKDSB:3:1'", "account")]);
    malformed::<HkdsbV1>(&[
        (format!("HKDSB:3:1+{ACCOUNT}+20261301'").as_bytes(), "from"),
        (format!("HKDSB:3:1+{ACCOUNT}+++0'").as_bytes(), "max_entries"),
    ]);
    assert_encode_fails(&HkdsbV1 { max_entries: Some(num(0)), ..all }, EncodeError::Invalid { field: "max_entries" });
}

#[test]
fn hidsb_describes_one_debit() {
    // [Messages C.10.2.5.3] fourteen elements after the head.
    assert_encodes(&hidsb(), 4, Some(3), hidsb_wire().as_bytes());
    assert_decodes(hidsb_wire().as_bytes(), &hidsb());
    // Only what is mandatory, with a time, returned.
    let least = HidsbV1 {
        booked: Tsp { date: date(2026, 11, 30), time: Some(time(8, 30, 0)) },
        transaction_code: None,
        end_to_end_id: None,
        mandate_id: None,
        creditor_id: None,
        purpose: None,
        order_id: None,
        value_date: None,
        revoked: true,
        revoked_on: Some(date(2026, 12, 1)),
        ..hidsb()
    };
    let wire =
        format!("HIDSB:4:1:3+{ACCOUNT}+20261130:083000+49,9:EUR+{CREDITOR}+Sportverein Muster++++++++J+20261201'");
    assert_encodes(&least, 4, Some(3), wire.as_bytes());
    assert_decodes(wire.as_bytes(), &least);

    let without = |from: &str, to: &str| hidsb_wire().replacen(from, to, 1);
    missing::<HidsbV1>(&[
        (without("+20261130+49", "++49").as_bytes(), "booked"),
        (without("+49,9:EUR+", "++").as_bytes(), "amount"),
        (without("+N'", "'").as_bytes(), "revoked"),
    ]);
    // A debit without its creditor, both mandatory, is still one the user
    // can return: it is read, with a deviation.
    use kontofux_fints::compat::{Conformance, DeviationKind, Deviations};
    use kontofux_fints::v3::segment::{DecodeCx, codec};
    for bare in [without("Sportverein Muster", ""), without(CREDITOR, "")] {
        let mut deviations = Deviations::new();
        let mut cx = DecodeCx::new(Conformance::Tolerant, &mut deviations);
        let read = codec::from_bytes::<HidsbV1>(bare.as_bytes(), &mut cx).unwrap().segment;
        assert!(read.creditor_name.is_none() || read.creditor_account.is_none());
        assert_eq!(read.order_id, hidsb().order_id);
        assert!(deviations.as_slice().iter().any(|seen| seen.kind() == DeviationKind::MissingMandatory));
    }
    malformed::<HidsbV1>(&[(without("+N'", "+X'").as_bytes(), "revoked")]);
    too_long::<HidsbV1>(without("Sportverein Muster", &"N".repeat(71)).as_bytes());
    assert_encode_fails(&HidsbV1 { amount: eur(0, 0), ..hidsb() }, EncodeError::Invalid { field: "amount" });
}

#[test]
fn hkdsw_names_the_debit_by_its_data_or_by_the_banks_id() {
    // [Messages C.10.2.5.2] twelve elements, the reason between creditor id
    // and purpose.
    let wire = format!(
        "HKDSW:3:1+{ACCOUNT}+20261130+49,9:EUR+{CREDITOR}+Sportverein Muster+NDDT?+105+BEITRAG-11+MANDAT-7\
         +DE98ZZZ09999999999+MD06+Beitrag November+DSB-0001'"
    );
    assert_encodes(&hkdsw(), 3, None, wire.as_bytes());
    assert_decodes(wire.as_bytes(), &hkdsw());

    let by_id = HkdswV1 {
        account: None,
        booked: None,
        amount: None,
        creditor_account: None,
        creditor_name: None,
        transaction_code: None,
        end_to_end_id: None,
        mandate_id: None,
        creditor_id: None,
        reason: Some(ReturnReasonCode::NoMandate),
        purpose: None,
        order_id: Some(an("DSB-0001")),
    };
    // The absent groups keep their one place at segment level.
    assert_encodes(&by_id, 3, None, b"HKDSW:3:1++++++++++MD01++DSB-0001'");
    assert_decodes(b"HKDSW:3:1++++++++++MD01++DSB-0001'", &by_id);

    malformed::<HkdswV1>(&[(b"HKDSW:3:1++++++++++MD02++DSB-0001'", "reason")]);
    too_long::<HkdswV1>(format!("HKDSW:3:1++++++++++++{}'", "I".repeat(100)).as_bytes());
    let nothing = HkdswV1 { amount: Some(Btg { value: eur(0, 0).value, ..eur(1, 0) }), ..hkdsw() };
    assert_encode_fails(&nothing, EncodeError::Invalid { field: "amount" });
}

#[test]
fn the_parameters_of_both_transactions() {
    // [Messages D "Parameter Bestand SEPA-Lastschriftwiderspruch"] Eingabe
    // Anzahl Einträge erlaubt, Zeitraum möglich, Speicherzeitraum num ..4 > 0;
    // ["Parameter SEPA-Lastschriftwiderspruch"] Senden der Auftragsdaten
    // erforderlich jn M, Rückgabepreis btg O.
    let hidsbs = |retention| HidsbsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ReturnableDebitsParameters {
            max_entries_allowed: false,
            period_allowed: true,
            retention_days: num(retention),
        },
    };
    assert_encodes(&hidsbs(56), 11, Some(4), b"HIDSBS:11:1:4+1+1+0+N:J:56'");
    assert_decodes(b"HIDSBS:11:1:4+1+1+0+N:J:56'", &hidsbs(56));
    missing::<HidsbsV1>(&[(b"HIDSBS:11:1:4+1+1+0+N:J'", "parameters")]);
    assert_encode_fails(&hidsbs(0), EncodeError::Invalid { field: "parameters" });

    let hidsws = |order_data_required, price| HidswsV1 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: ReturnDebitParameters { order_data_required, price },
    };
    assert_encodes(&hidsws(true, None), 12, Some(4), b"HIDSWS:12:1:4+1+1+0+J'");
    assert_decodes(b"HIDSWS:12:1:4+1+1+0+J'", &hidsws(true, None));
    assert_encodes(&hidsws(false, Some(eur(35, 1))), 12, Some(4), b"HIDSWS:12:1:4+1+1+0+N:3,5:EUR'");
    assert_decodes(b"HIDSWS:12:1:4+1+1+0+N:3,5:EUR'", &hidsws(false, Some(eur(35, 1))));
    missing::<HidswsV1>(&[(b"HIDSWS:12:1:4+1+1+0'", "parameters")]);
}

#[test]
fn a_trace_never_shows_who_collected_what() {
    let (listed, returned) = (format!("{:?}", hidsb()), format!("{:?}", hkdsw()));
    for shown in [listed, returned] {
        for content in ["Sportverein", "MANDAT-7", "BEITRAG", "Beitrag", "DE98ZZZ", "DE0212030000", "DE8937040044"] {
            assert!(!shown.contains(content), "{shown}");
        }
    }
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let tsp = Tsp { date: generated::day(generator), time: optional(generator, |_| time(8, 30, 15)) };
        let request = HkdsbV1 {
            account: generated::kti(generator),
            from: optional(generator, generated::day),
            until: optional(generator, generated::day),
            max_entries: optional(generator, generated::max_entries),
            touchdown: optional(generator, generated::touchdown),
        };
        assert_value_round_trip(&request, seed);
        let listed = HidsbV1 {
            account: generated::kti(generator),
            booked: tsp,
            creditor_account: Some(generated::kti(generator)),
            creditor_name: Some(generated::an(generator)),
            transaction_code: optional(generator, generated::an),
            end_to_end_id: optional(generator, generated::an),
            mandate_id: optional(generator, generated::an),
            creditor_id: optional(generator, generated::an),
            purpose: optional(generator, generated::an),
            order_id: optional(generator, generated::an),
            value_date: optional(generator, generated::day),
            revoked: generator.one_in(2),
            revoked_on: optional(generator, generated::day),
            ..hidsb()
        };
        assert_value_round_trip(&listed, seed);
        let order = HkdswV1 {
            account: optional(generator, generated::kti),
            booked: optional(generator, |_| tsp),
            creditor_account: optional(generator, generated::kti),
            creditor_name: optional(generator, generated::an),
            purpose: optional(generator, generated::an),
            reason: optional(generator, |_| ReturnReasonCode::NoMandate),
            order_id: optional(generator, generated::an),
            ..hkdsw()
        };
        assert_value_round_trip(&order, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E.1] nos. 32 to 34, 366, 367: version 1 each.
    assert_eq!((Hkdsb::ID, Hkdsb::IMPLEMENTED), (HkdsbV1::ID, [1].as_slice()));
    assert_eq!((Hidsb::ID, Hidsb::IMPLEMENTED), (HidsbV1::ID, [1].as_slice()));
    assert_eq!((Hidsbs::ID, Hidsbs::IMPLEMENTED), (HidsbsV1::ID, [1].as_slice()));
    assert_eq!((Hkdsw::ID, Hkdsw::IMPLEMENTED), (HkdswV1::ID, [1].as_slice()));
    assert_eq!((Hidsws::ID, Hidsws::IMPLEMENTED), (HidswsV1::ID, [1].as_slice()));
}
