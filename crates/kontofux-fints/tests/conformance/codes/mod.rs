//! [Codes] the return codes, [Formals B.7.5] their concept:
//! `kontofux_fints::feedback`.

mod verdict;

use kontofux_fints::feedback::{Class, Feedback, FeedbackSet, Known, ReturnCode, Scope};
use kontofux_fints::types::ElementRef;

fn code(value: u16) -> ReturnCode {
    ReturnCode::new(value).unwrap()
}

#[test]
fn the_first_digit_is_the_class() {
    // [Formals G "Rückmeldungscode"] 0: Erfolg, 3: Warnung, 9: Fehler;
    // [Codes B.2] 1xxx: Hinweise (FinTS 4 only).
    let cases = [
        (10, Class::Success),
        (100, Class::Success),
        (999, Class::Success),
        (1040, Class::Info),
        (3040, Class::Warning),
        (3999, Class::Warning),
        (9000, Class::Error),
        (9999, Class::Error),
        (2000, Class::Unknown),
        (5000, Class::Unknown),
    ];
    for (value, class) in cases {
        assert_eq!(code(value).class(), class, "{value:04}");
    }
}

#[test]
fn a_return_code_has_four_digits() {
    // [Formals G "Rückmeldung"] Rückmeldungscode dig 4.
    assert!(ReturnCode::new(10_000).is_err());
    assert_eq!(code(10).to_string(), "0010");
}

#[test]
fn the_codes_the_engine_acts_on_are_known() {
    // [Codes B.1, B.3, B.4], [PINTAN B.6], [Formals B.7.5.2, C.3.1.3, C.4.3].
    let cases = [
        (10, Known::Accepted),                 // Codes B.1 Entgegengenommen
        (20, Known::Executed),                 // Codes B.1 Ausgeführt
        (30, Known::ScaRequired),              // PINTAN B.6.1 Sicherheitsfreigabe erforderlich
        (100, Known::DialogEnded),             // Formals C.4.3 Dialog beendet
        (900, Known::ApprovalValid),           // PINTAN B.6 TAN/Sicherheitsfreigabe gültig
        (3010, Known::NoEntries),              // Codes B.3 Nicht verfügbar
        (3040, Known::Touchdown),              // Codes B.3 weitere Informationen, Aufsetzpunkt
        (3050, Known::NotCurrent),             // Formals C.3.1.3 BPD/UPD nicht mehr aktuell
        (3075, Known::ScaRequiredFrom),        // PINTAN B.6.1
        (3076, Known::ScaExempt),              // PINTAN B.6.1
        (3078, Known::UnregisteredProduct),    // Codes B.3
        (3092, Known::PayeeCheckRequiredFrom), // Codes B.3, VOP C.10.7 Migrationsphase
        (3920, Known::TanMethods),             // PINTAN B.8.2
        (3945, Known::ApprovalVoid),           // Codes B.3
        (3955, Known::DecoupledRequested),     // PINTAN B.4.3.4 Schritt 1b
        (3956, Known::DecoupledPending),       // PINTAN B.4.3.4 Schritt 2b
        (3957, Known::WaitForPush),            // PINTAN B.4.3.4
        (9000, Known::StatusIndeterminate),    // Formals B.7.5.2 Status indifferent
        (9050, Known::PartlyFaulty),           // Codes B.4 Teilweise fehlerhaft
        (9075, Known::ScaMissing),             // PINTAN B.6.1
        (9078, Known::ProductRejected),        // Codes B.4
        (9110, Known::UnknownStructure),       // Formals B.7.5.2 Unbekannter Aufbau
        (9185, Known::ProtocolUnsupported),    // Formals C.3.1.3
        (9250, Known::PayeeCheckImpossible),   // Codes B.4, VOP C.10.7.1.1
        (9800, Known::DialogAborted),          // Codes B.4 Abgebrochen
        (9930, Known::PinLocked),              // Codes B.4
        (9941, Known::TanInvalid),             // PINTAN B.6
        (9942, Known::PinInvalid),             // PINTAN B.6
        (9951, Known::TanExpired),             // PINTAN B.6
    ];
    for (value, known) in cases {
        assert_eq!(code(value).known(), Some(known), "{value:04}");
    }
}

#[test]
fn bank_specific_codes_are_not_interpreted() {
    // [Codes B.1, B.3] 0950-0999, 3960-3999 "Individuell".
    for value in [950, 999, 3960, 3999] {
        assert_eq!(code(value).known(), None, "{value:04}");
    }
}

fn set() -> FeedbackSet {
    [
        Feedback::new(code(10), Scope::Message, "Nachricht entgegengenommen"),
        Feedback::new(code(3050), Scope::Segment { number: 4 }, "BPD nicht mehr aktuell"),
        Feedback::new(code(9210), Scope::Segment { number: 5 }, "Kontonummer existiert nicht")
            .with_element(ElementRef { element: 2, group_element: Some(1) }),
        Feedback::new(code(3920), Scope::Segment { number: 4 }, "Verfahren")
            .with_parameters(vec!["912".to_owned(), "913".to_owned()]),
    ]
    .into_iter()
    .collect()
}

#[test]
fn every_return_code_is_kept_in_wire_order() {
    // [Formals B.7.5.2] "Grundsätzlich werden dem Kunden alle auftretenden
    // Meldungen mitgeteilt."
    let codes: Vec<_> = set().iter().map(|feedback| feedback.code().get()).collect();
    assert_eq!(codes, [10, 3050, 9210, 3920]);
}

#[test]
fn return_codes_are_found_by_segment_and_class() {
    // [Formals B.7.3] one HIRMS per customer segment; [B.7.5.2] class 9
    // rejects the unit it refers to.
    let set = set();
    assert_eq!(set.for_segment(4).map(|feedback| feedback.code().get()).collect::<Vec<_>>(), [3050, 3920]);
    assert_eq!(set.errors().map(|feedback| feedback.scope()).collect::<Vec<_>>(), [Scope::Segment { number: 5 }]);
    assert!(set.has_errors());
    assert_eq!(set.warnings().count(), 2);
}

#[test]
fn parameters_and_element_references_are_kept() {
    // [Formals G "Rückmeldung"] Bezugsdatenelement, Rückmeldungsparameter;
    // [PINTAN B.8.2] 3920 with the methods as P1 to P10.
    let set = set();
    assert_eq!(set.find(ReturnCode::TAN_METHODS).unwrap().parameters(), ["912", "913"]);
    let error = set.find(code(9210)).unwrap();
    assert_eq!(error.element(), Some(ElementRef { element: 2, group_element: Some(1) }));
    assert_eq!(error.text(), "Kontonummer existiert nicht");
}

#[test]
fn the_warnings_about_pin_and_tan_media_are_known() {
    // [Codes B.3] what a bank asks of the user before anything else works:
    // a PIN change (3916, 3932, PINTAN B.4.3.1.2), lifting a lock (3931 "PIN
    // gesperrt. Entsperren mit GV PIN-Sperre aufheben möglich" or "TAN-
    // Generator gesperrt", 3938), activating a phone (3939, 3942).
    let known = [
        (3916, Known::PinChangeForced),
        (3931, Known::LockedUnlockable),
        (3932, Known::PinChangeRequired),
        (3938, Known::AccessLockedForNow),
        (3939, Known::MobileActivationRequired),
        (3942, Known::MobileActivationForced),
    ];
    for (value, meaning) in known {
        assert_eq!(code(value).known(), Some(meaning), "{value}");
        assert_eq!(code(value).class(), Class::Warning, "{value}");
    }
}
