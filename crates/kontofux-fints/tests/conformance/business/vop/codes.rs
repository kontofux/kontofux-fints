//! The return codes of Verification of Payee [VOP C.10.7.1.1, C.10.7.1.2,
//! C.10.7.2, E.8.1; Codes B.1, B.3, B.4]: their class and the meaning the
//! library gives them (`kontofux_fints::feedback`).

use kontofux_fints::feedback::{Class, Feedback, FeedbackSet, Known, ReturnCode, Scope};

fn code(value: u16) -> ReturnCode {
    ReturnCode::new(value).unwrap()
}

#[test]
fn vop_return_codes_have_their_class_and_meaning() {
    let cases = [
        (10, Class::Success, Known::Accepted),      // VOP C.10.7.1.2 HKVPA entgegengenommen
        (20, Class::Success, Known::Executed),      // VOP C.10.7.1.2 HKVPA: Auftrag ausgeführt
        (25, Class::Success, Known::PayeeMatch),    // Codes B.1 Keine Namensabweichung
        (3040, Class::Warning, Known::Touchdown),   // VOP E.8.1 Abbildung 4: polling a large result
        (3076, Class::Warning, Known::ScaExempt),   // VOP E.8.1 item 2: with 3091, executed directly
        (3090, Class::Warning, Known::PayeeResult), // Codes B.3 Ergebnis Namensabgleich prüfen
        (3091, Class::Warning, Known::PayeeConfirmationNotNeeded), // Codes B.3 VOP-Ausführungsauftrag nicht benötigt
        (3093, Class::Warning, Known::PayeeCheckPending), // Codes B.3 noch in Bearbeitung
        (3094, Class::Warning, Known::PayeeCheckComplete), // Codes B.3 Namensabgleich ist komplett
        (3095, Class::Warning, Known::NoPayeeResult), // Codes B.3 Kein VOP-Prüfergebnis vorhanden
        (3945, Class::Warning, Known::ApprovalVoid), // Codes B.3 Freigabe kann nicht erteilt werden
        (9076, Class::Error, Known::PayeeCheckRequired), // Codes B.4 Namensabgleich erforderlich
    ];
    for (value, class, known) in cases {
        assert_eq!((code(value).class(), code(value).known()), (class, Some(known)), "{value:04}");
    }
}

#[test]
fn the_vop_constants_have_the_values_of_the_codes_document() {
    // [Codes B.1, B.3, B.4] as above.
    let constants = [
        (ReturnCode::PAYEE_MATCH, 25),
        (ReturnCode::PAYEE_RESULT, 3090),
        (ReturnCode::PAYEE_CONFIRMATION_NOT_NEEDED, 3091),
        (ReturnCode::PAYEE_CHECK_PENDING, 3093),
        (ReturnCode::PAYEE_CHECK_COMPLETE, 3094),
        (ReturnCode::NO_PAYEE_RESULT, 3095),
        (ReturnCode::APPROVAL_VOID, 3945),
        (ReturnCode::PAYEE_CHECK_REQUIRED, 9076),
    ];
    for (constant, value) in constants {
        assert_eq!(constant.get(), value);
    }
}

#[test]
fn the_vop_deadline_is_a_warning_with_a_date() {
    // [VOP C.10.7] migration phase; [Codes B.3] 3092 "Namensabgleich
    // erforderlich ab dem %1", Bezug Nachricht or Auftrag, parameter Datum.
    let deadline = Feedback::new(code(3092), Scope::Message, "Namensabgleich erforderlich ab dem 09.10.2025")
        .with_parameters(vec!["20251009".to_owned()]);
    assert_eq!(deadline.code().class(), Class::Warning);
    assert_eq!(deadline.parameters(), ["20251009"]);
    assert!(code(3092).known().is_some(), "3092 is a code the engine reports as a VoP deadline");
}

#[test]
fn an_impossible_check_is_an_error_of_the_order() {
    // [Codes B.4] 9250 "Namensabgleich nicht möglich. Bitte später erneut
    // oder über Opt-Out einreichen", Bezug Auftrag; [VOP C.10.7.1.1].
    assert_eq!(code(9250).class(), Class::Error);
    assert!(code(9250).known().is_some(), "9250 is a code the engine reports as an impossible VoP check");
}

#[test]
fn both_meanings_of_0025_are_a_match() {
    // [Codes B.1] 0025 "Keine Namensabweichung" and, in the migration phase,
    // "Namensabgleich wird noch nicht durchgeführt": "Der weitere VOP-Ablauf
    // entspricht dem Ablauf bei keiner Namensabweichung."
    assert_eq!(code(25), ReturnCode::PAYEE_MATCH);
    assert_eq!(code(25).known(), Some(Known::PayeeMatch));
}

#[test]
fn a_rejected_confirmation_is_an_error_without_vop_meaning() {
    // [VOP C.10.7.1.2] HKVPA: 9010 "VOP-ID stimmt nicht überein", "VOP-ID
    // unbekannt", "Auftrag weicht vom Ursprungsauftrag ab"; 9210 "Auftrag
    // existiert nicht bzw. wurde bereits ausgeführt". General codes, read
    // with the segment they refer to.
    for value in [9010, 9210] {
        assert_eq!((code(value).class(), code(value).known()), (Class::Error, None), "{value:04}");
    }
}

#[test]
fn approval_void_is_a_warning_about_the_hktan() {
    // [VOP E.8.1 Abbildung 4] answer to HKVPP 3, HKCCS 4, HKTAN 5 with a
    // deviation: 3090 for the check, 3945 "zu HKTAN"; [Codes B.3] 3945 is a
    // warning: the message failed in nothing, the HKTAN is void.
    let answer: FeedbackSet = [
        Feedback::new(code(10), Scope::Message, "Nachricht entgegengenommen"),
        Feedback::new(ReturnCode::PAYEE_RESULT, Scope::Segment { number: 3 }, "Ergebnis Namensabgleich prüfen"),
        Feedback::new(ReturnCode::APPROVAL_VOID, Scope::Segment { number: 5 }, "Freigabe kann nicht erteilt werden"),
    ]
    .into_iter()
    .collect();
    assert!(!answer.has_errors());
    let on_hktan: Vec<_> = answer.for_segment(5).map(Feedback::code).collect();
    assert_eq!(on_hktan, [ReturnCode::APPROVAL_VOID]);
}
