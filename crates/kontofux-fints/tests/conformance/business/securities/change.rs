//! [Messages C.4.1.3.2] Orderänderung: HKWOA, HIWOA and HIWOAS in version
//! 4, with "Parameter Wertpapierorderänderung" (DEG version 4)
//! [Messages D].

use kontofux_fints::types::Currency;
use kontofux_fints::v3::segment::business::securities::OrderStatus;
use kontofux_fints::v3::segment::business::securities::change::{
    ChangeParameters, ClearingAccountChange, Hiwoa, HiwoaV4, Hiwoas, HiwoasV4, Hkwoa, HkwoaV4,
};
use kontofux_fints::v3::segment::element::Txt;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::{EncodeError, Family, Role, Segment};

use super::{depot, information_ref};
use crate::business::values::generated::{self, optional};
use crate::business::values::{assert_value_round_trip, date, decimal, eur, kti, segment_row};
use crate::segments::{malformed, missing, too_long};
use crate::support::generate::Generator;
use crate::support::segments::{an, assert_decodes, assert_encode_fails, assert_encodes, num};

/// A change of order ORDER-0001 that changes nothing yet.
fn change() -> HkwoaV4 {
    HkwoaV4 {
        depot: depot(),
        order_id: Some(an("ORDER-0001")),
        order_number: None,
        limit_kind: None,
        limit_currency: None,
        price_limit: None,
        stop_limit: None,
        second_price_limit: None,
        trailing_distance: None,
        percent_limit: None,
        stop_limit_percent: None,
        second_price_limit_percent: None,
        trailing_distance_percent: None,
        time_limit_kind: None,
        time_limit: None,
        clearing_account: None,
        nominal: None,
        phone: None,
        information: Vec::new(),
    }
}

fn eur_currency() -> Currency {
    Currency::new("EUR").unwrap()
}

#[test]
fn the_segments_have_the_identifier_version_and_kind_of_their_tables() {
    let rows = [
        (segment_row::<HkwoaV4>(), "HKWOA", 4, Role::Request),
        (segment_row::<HiwoaV4>(), "HIWOA", 4, Role::Response),
        (segment_row::<HiwoasV4>(), "HIWOAS", 4, Role::Parameter),
    ];
    for ((id, version, role), expected_id, expected_version, expected_role) in rows {
        assert_eq!((id.as_str(), version, role), (expected_id, expected_version, expected_role));
    }
}

#[test]
fn a_new_price_limit_is_a_value_in_its_currency() {
    // [Messages C.4.1.3.2] "Es sind nur diejenigen Felder zu belegen, die
    // tatsächlich geändert werden sollen": Art des Limits, Limitwährung,
    // Preislimit, Wert.
    let limit = HkwoaV4 {
        limit_kind: Some(an("LMTO")),
        limit_currency: Some(eur_currency()),
        price_limit: Some(decimal(1255, 1)),
        ..change()
    };
    let bytes = b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001++LMTO+EUR+125,5'";
    assert_encodes(&limit, 3, None, bytes);
    assert_decodes(bytes, &limit);
}

#[test]
fn a_stop_limit_may_be_a_percentage_without_currency() {
    // [Messages C.4.1.3.2] Stopplimit, Prozent "O: „Stoplimit, Wert“ leer";
    // Limitwährung only with a value.
    let percent = HkwoaV4 { limit_kind: Some(an("STOP")), stop_limit_percent: Some(decimal(55, 1)), ..change() };
    let bytes = b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001++STOP+++++++5,5'";
    assert_encodes(&percent, 3, None, bytes);
    assert_decodes(bytes, &percent);
}

#[test]
fn a_new_time_limit_names_the_order_by_its_number() {
    // [Messages C.4.1.3.2] Ordernummer "M: „Auftragsidentifikation“ leer";
    // Art des Zeitlimits an 4, Zeitlimit dat.
    let dated = HkwoaV4 {
        order_id: None,
        order_number: Some(an("4711")),
        time_limit_kind: Some(an("GTDT")),
        time_limit: Some(date(2026, 12, 31)),
        ..change()
    };
    let bytes = b"HKWOA:3:4+9900000001::280:12345678++4711+++++++++++GTDT+20261231'";
    assert_encodes(&dated, 3, None, bytes);
    assert_decodes(bytes, &dated);
}

#[test]
fn account_quantity_phone_and_information_are_the_last_elements() {
    // [Messages C.4.1.3.2] Verrechnungskonto kti, Nominale wrt, Telefon
    // an ..35, Referenz auf wichtige Informationen (up to 99).
    let more = HkwoaV4 {
        clearing_account: Some(kti()),
        nominal: Some(decimal(20, 0)),
        phone: Some(an("030 1234567")),
        information: vec![information_ref()],
        ..change()
    };
    let bytes = b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001++++++++++++++DE89370400440532013000:TESTDEFFXXX\
+20,+030 1234567+1::20261201:4'";
    assert_encodes(&more, 3, None, bytes);
    assert_decodes(bytes, &more);
}

#[test]
fn hkwoa_table() {
    missing::<HkwoaV4>(&[(b"HKWOA:3:4'", "depot")]);
    // Art des Limits is `an 4`: longer is a length deviation [Formals B.4].
    too_long::<HkwoaV4>(b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001++LMTOX'");
    malformed::<HkwoaV4>(&[
        (b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001+++EURO+1,'", "limit_currency"),
        (b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001++++12.5'", "price_limit"),
    ]);
}

#[test]
fn hkwoa_names_the_order_by_at_least_one_identifier() {
    // [Messages C.4.1.3.2] Auftragsidentifikation "M: „Ordernummer“ leer".
    missing::<HkwoaV4>(&[(b"HKWOA:3:4+9900000001::280:12345678+++LMTO'", "order_id")]);
    let anonymous = HkwoaV4 { order_id: None, ..change() };
    assert_encode_fails(&anonymous, EncodeError::Missing { field: "order_id" });
}

#[test]
fn a_limit_is_a_value_or_a_percentage_never_both() {
    // [Messages C.4.1.3.2] Preislimit, Wert "O: „Prozentlimit“ leer, N:
    // sonst"; Prozentlimit "O: „Preislimit, Wert“ leer, N: sonst".
    let both = HkwoaV4 {
        limit_currency: Some(eur_currency()),
        price_limit: Some(decimal(125, 0)),
        percent_limit: Some(decimal(98, 0)),
        ..change()
    };
    assert_encode_fails(&both, EncodeError::NotAllowed { field: "percent_limit" });
    malformed_or_missing_currency();
}

/// [Messages C.4.1.3.2] Limitwährung "M: „Prozentlimit“ leer und
/// „Preislimit, Wert“, „Stoplimit, Wert“, „2. Preislimit“ oder
/// „Trailingabstand, Wert“ belegt; N: sonst".
fn malformed_or_missing_currency() {
    let without = HkwoaV4 { stop_limit: Some(decimal(100, 0)), ..change() };
    assert_encode_fails(&without, EncodeError::Missing { field: "limit_currency" });
    missing::<HkwoaV4>(&[(b"HKWOA:3:4+9900000001::280:12345678+ORDER-0001+++++100,'", "limit_currency")]);
    let only_percent =
        HkwoaV4 { limit_currency: Some(eur_currency()), percent_limit: Some(decimal(98, 0)), ..change() };
    assert_encode_fails(&only_percent, EncodeError::NotAllowed { field: "limit_currency" });
}

#[test]
fn hiwoa_reports_new_and_old_identifiers() {
    // [Messages C.4.1.3.2] "In diesem Fall muss dem Kundensystem im DE
    // „Auftragsidentifikation“ die neu vergebene und im DE
    // „Auftragsidentifikation alt“ … die bisherige … mitgeteilt werden."
    let replaced = HiwoaV4 {
        resend_required: false,
        order_id: Some(an("ORDER-0002")),
        previous_order_id: Some(an("ORDER-0001")),
        order_number: None,
        previous_order_number: None,
        status: Some(OrderStatus::Accepted),
        information: Some(Txt::new("Aenderung vorgemerkt.").unwrap()),
        important_information: Vec::new(),
    };
    let bytes = b"HIWOA:4:4:3+N+ORDER-0002+ORDER-0001+++2+Aenderung vorgemerkt.'";
    assert_decodes(bytes, &replaced);
    assert_encodes(&replaced, 4, Some(3), bytes);
    missing::<HiwoaV4>(&[(b"HIWOA:4:4:3'", "resend_required")]);
}

#[test]
fn hiwoas_names_what_may_be_changed() {
    // [Messages D "Parameter Wertpapierorderänderung", group version 4].
    let parameters = ChangeParameters {
        limit_kind_changeable: true,
        limit_kinds: Some(an("LMTO;STOP")),
        price_limit_changeable: true,
        stop_limit_changeable: true,
        second_price_limit_changeable: false,
        trailing_distance_changeable: false,
        time_limit_kind_changeable: false,
        time_limits: None,
        time_limit_changeable: true,
        clearing_account: ClearingAccountChange::Internal,
        phone_mandatory: false,
        nominal_changeable: true,
        information_mandatory: false,
        max_order_value: None,
    };
    let expected =
        HiwoasV4 { max_orders: num(1), min_signatures: num(1), security_class: SecurityClass::None, parameters };
    let bytes = b"HIWOAS:16:4:4+1+1+0+J:LMTO;STOP:J:J:N:N:N::J:1:N:J:N'";
    assert_decodes(bytes, &expected);
    assert_encodes(&expected, 16, Some(4), bytes);
    let other = b"HIWOAS:16:4:4+1+1+0+N::J:N:N:N:J:GDAY;GTMO:J:2:J:N:J:50000,:EUR'";
    let decoded = crate::support::segments::decode::<HiwoasV4>(other).unwrap().segment;
    assert_eq!(decoded.parameters.max_order_value, Some(eur(50_000, 0)));
    assert_eq!(decoded.parameters.clearing_account, ClearingAccountChange::Any);
    malformed::<HiwoasV4>(&[(b"HIWOAS:16:4:4+1+1+0+J:LMTO:J:J:N:N:N::J:3:N:J:N'", "parameters")]);
}

#[test]
fn generated_segments_round_trip() {
    for seed in 0..200 {
        let generator = &mut Generator::new(seed);
        let request = HkwoaV4 {
            depot: generated::ktv(generator),
            order_number: optional(generator, generated::an),
            time_limit: optional(generator, generated::day),
            clearing_account: optional(generator, generated::kti),
            phone: optional(generator, generated::an),
            ..change()
        };
        assert_value_round_trip(&request, seed);
    }
}

#[test]
fn the_families_name_the_implemented_versions() {
    // [Messages E] WOA 3, 4: version 4 is implemented.
    assert_eq!((Hkwoa::ID, Hkwoa::IMPLEMENTED), (HkwoaV4::ID, [4].as_slice()));
    assert_eq!((Hiwoa::ID, Hiwoa::IMPLEMENTED), (HiwoaV4::ID, [4].as_slice()));
    assert_eq!((Hiwoas::ID, Hiwoas::IMPLEMENTED), (HiwoasV4::ID, [4].as_slice()));
}
