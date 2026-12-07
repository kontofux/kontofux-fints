//! [PINTAN B.5.1 c), B.5.2 c), D "Verfahrensparameter Zwei-Schritt-Verfahren"
//! #6 and #7] HITANS version 6 and 7.

use kontofux_fints::types::TanMethodId;
use kontofux_fints::v3::segment::parameters::SecurityClass;
use kontofux_fints::v3::segment::pintan::{
    AccountRequirement, HitansV6, HitansV7, InitMode, MultiTanTiming, OrderHashMethod, ProcessVariant, Requirement,
    TanFormat, TwoStepMethodV6, TwoStepMethodV7, TwoStepParametersV6, TwoStepParametersV7,
};

use super::{malformed, missing};
use crate::support::segments::{an, assert_decodes, assert_round_trip, decode, num};

/// The HITANS of the golden exchanges' BPD (`tests/vectors/dialogs`).
const V6: &[u8] = b"HITANS:9:6:3+1+1+0+J:N:0:912:2:HHD1.4:HHD:1.4:Smart-TAN optic:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N:1'";
const V7: &[u8] = b"HITANS:10:7:3+1+1+0+J:N:0:912:2:HHD1.4:HHD:1.4:Smart-TAN optic:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N:1\
::::::913:2:Decoupled:Decoupled::App-Freigabe:::Freigabe:2048:N:1:N:0:0:N:N:00:0:N::5:2:2:J:J'";

fn chip_tan_v6() -> TwoStepMethodV6 {
    TwoStepMethodV6 {
        function: TanMethodId::new(912).unwrap(),
        process: ProcessVariant::Two,
        technical_id: an("HHD1.4"),
        dk_method: Some(an("HHD")),
        dk_version: Some(an("1.4")),
        name: an("Smart-TAN optic"),
        max_tan_len: num(6),
        tan_format: TanFormat::Numeric,
        return_text: an("TAN"),
        max_return_len: num(2048),
        multi_tan: false,
        multi_tan_timing: MultiTanTiming::Synchronous,
        cancel_allowed: false,
        sms_account: Requirement::NotAllowed,
        ordering_account: AccountRequirement::NotAllowed,
        challenge_class_required: false,
        challenge_structured: true,
        init_mode: InitMode::Cleartext,
        medium_name: Requirement::NotAllowed,
        hhd_uc_required: false,
        active_media: Some(num(1)),
    }
}

#[test]
fn hitans_6_decodes() {
    // [PINTAN B.5.1 c)] and Verfahrensparameter #6: 21 elements per method.
    let expected = HitansV6 {
        max_orders: num(1),
        min_signatures: num(1),
        security_class: SecurityClass::None,
        parameters: TwoStepParametersV6 {
            one_step_allowed: true,
            multiple_orders: false,
            order_hash: OrderHashMethod::None,
            methods: vec![chip_tan_v6()],
        },
    };
    assert_decodes(V6, &expected);
    assert_round_trip::<HitansV6>(V6);
}

#[test]
fn hitans_7_decodes_a_tan_and_a_decoupled_method() {
    // [PINTAN B.5.2 c)] and Verfahrensparameter #7: 26 elements per method;
    // for "Decoupled" no TAN length and format, but the polling parameters.
    let decoupled = TwoStepMethodV7 {
        function: TanMethodId::new(913).unwrap(),
        process: ProcessVariant::Two,
        technical_id: an("Decoupled"),
        dk_method: Some(an("Decoupled")),
        dk_version: None,
        name: an("App-Freigabe"),
        max_tan_len: None,
        tan_format: None,
        return_text: an("Freigabe"),
        max_return_len: num(2048),
        multi_tan: false,
        multi_tan_timing: MultiTanTiming::Synchronous,
        cancel_allowed: false,
        sms_account: Requirement::NotAllowed,
        ordering_account: AccountRequirement::NotAllowed,
        challenge_class_required: false,
        challenge_structured: false,
        init_mode: InitMode::Cleartext,
        medium_name: Requirement::NotAllowed,
        hhd_uc_required: false,
        active_media: None,
        max_polls: Some(num(5)),
        first_wait: Some(num(2)),
        next_wait: Some(num(2)),
        manual_confirmation: Some(true),
        automatic_polling: Some(true),
    };
    let decoded = decode::<HitansV7>(V7).unwrap().segment;
    assert_eq!(decoded.parameters.methods.len(), 2);
    assert_eq!(decoded.parameters.methods[1], decoupled);
    assert_eq!(decoded.parameters.methods[0].max_tan_len, Some(num(6)));
    assert_eq!(decoded.parameters.methods[0].max_polls, None);
    assert_round_trip::<HitansV7>(V7);
    let TwoStepParametersV7 { one_step_allowed, multiple_orders, order_hash, .. } = decoded.parameters;
    assert_eq!((one_step_allowed, multiple_orders, order_hash), (true, false, OrderHashMethod::None));
}

#[test]
fn hitans_table() {
    // [Formals D.6] the parameter head is M; [PINTAN D] at least one method
    // (M 1..98), Sicherheitsfunktion 900 to 997, Initialisierungsmodus 00,
    // 01, 02, Auftraggeberkonto erforderlich 0, 2.
    missing::<HitansV6>(&[
        (b"HITANS:9:6:3++1+0+J:N:0:912:2:HHD1.4::::x:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N'", "max_orders"),
        (b"HITANS:9:6:3+1+1+0+J:N:0'", "parameters"),
    ]);
    malformed::<HitansV6>(&[
        (b"HITANS:9:6:3+1+1+0+J:N:0:999:2:HHD1.4:::x:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N'", "parameters"),
        (b"HITANS:9:6:3+1+1+0+J:N:0:912:2:HHD1.4:::x:6:1:TAN:2048:N:1:N:0:0:N:J:03:0:N'", "parameters"),
        (b"HITANS:9:6:3+1+1+0+J:N:0:912:2:HHD1.4:::x:6:1:TAN:2048:N:1:N:0:1:N:J:00:0:N'", "parameters"),
        (b"HITANS:9:6:3+1+1+0+J:N:3:912:2:HHD1.4:::x:6:1:TAN:2048:N:1:N:0:0:N:J:00:0:N'", "parameters"),
    ]);
}
