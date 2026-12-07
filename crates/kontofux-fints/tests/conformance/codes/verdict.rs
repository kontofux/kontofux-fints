//! [Formals B.7.5.2] "Reaktionsvorschriften": what the return codes of one
//! bank message say about each order of the customer message, also when the
//! message carried several orders and they fared differently.

use kontofux_fints::feedback::{Feedback, FeedbackSet, Scope, Verdict};

use super::code;

/// A message's return codes: `(code, None)` for HIRMG, `(code, Some(n))` for
/// the HIRMS of customer segment `n`.
fn codes(entries: &[(u16, Option<u16>)]) -> FeedbackSet {
    entries
        .iter()
        .map(|&(value, segment)| {
            let scope = segment.map_or(Scope::Message, |number| Scope::Segment { number });
            Feedback::new(code(value), scope, "Text")
        })
        .collect()
}

#[test]
fn success_and_warnings_accept_the_order() {
    // [Formals B.7.5.2] combinations 1 to 4: "Auftrag angenommen", also a
    // warning alone (3040, a partial answer with a touchdown point).
    let cases: &[&[(u16, Option<u16>)]] = &[
        &[(10, None), (20, Some(3))],
        &[(10, None), (20, Some(3)), (3920, Some(3))],
        &[(10, None), (3040, Some(3))],
        &[(3060, None), (3040, Some(3)), (3010, Some(3))],
    ];
    for entries in cases {
        assert_eq!(codes(entries).verdict(3), Verdict::Accepted, "{entries:?}");
    }
}

#[test]
fn an_error_for_the_segment_rejects_its_order() {
    // [Formals B.7.5.2] combinations 5 to 8: "Auftrag abgelehnt", also with
    // warnings beside the error.
    let cases: &[&[(u16, Option<u16>)]] = &[
        &[(9050, None), (9210, Some(3))],
        &[(9050, None), (3020, Some(3)), (9210, Some(3))],
        &[(9050, None), (9160, Some(3)), (9210, Some(3))],
    ];
    for entries in cases {
        assert_eq!(codes(entries).verdict(3), Verdict::Rejected, "{entries:?}");
    }
}

#[test]
fn orders_of_one_message_are_judged_one_by_one() {
    // [Formals B.7.5.2] "Auch wenn einzelne Aufträge einer Nachricht
    // inkorrekt sind, müssen andere korrekte Aufträge in derselben Nachricht
    // vom Kreditinstitut ausgeführt werden." [Codes B.4] 9050 for the
    // message: at least one order is faulty.
    let set = codes(&[(9050, None), (20, Some(3)), (9210, Some(4)), (3076, Some(5))]);
    assert_eq!(set.verdict(3), Verdict::Accepted);
    assert_eq!(set.verdict(4), Verdict::Rejected);
    assert_eq!(set.verdict(5), Verdict::Accepted);
}

#[test]
fn a_rejected_message_rejects_every_order() {
    // [Formals B.7.5.2] "bei Syntaxfehlern in administrativen Segmenten ...
    // ist stets die gesamte Nachricht abzulehnen"; 9110 "Unbekannter
    // Aufbau", 9800 "Abgebrochen", 9340 "Signatur fehlerhaft" [Codes B.4].
    for message_code in [9110, 9340, 9800] {
        let set = codes(&[(message_code, None)]);
        assert_eq!(set.verdict(3), Verdict::Rejected, "{message_code}");
    }
}

#[test]
fn a_segment_without_codes_takes_those_of_the_message() {
    // [Formals B.7.5.2] "Falls die Nachricht insgesamt fehlerfrei ist,
    // brauchen für die einzelnen Segmente keine Erfolgsmeldungen
    // rückgemeldet werden"; [B.7.3] the HIRMS "kann ... entfallen".
    let set = codes(&[(10, None), (20, Some(4))]);
    assert_eq!(set.verdict(3), Verdict::Accepted);
}

#[test]
fn status_indifferent_is_neither_accepted_nor_rejected() {
    // [Formals B.7.5.2] 9000 "Status indifferent": "Das Kundenprodukt darf
    // den Auftrag anschließend nicht erneut einreichen"; [Codes B.4] Bezug
    // Nachricht, Auftragsliste or Auftrag.
    for entries in [&[(9000, Some(3))][..], &[(9000, None)], &[(9050, None), (9000, Some(3)), (3020, Some(3))]] {
        assert_eq!(codes(entries).verdict(3), Verdict::Indeterminate, "{entries:?}");
    }
}

#[test]
fn a_partly_faulty_message_says_nothing_about_a_segment_without_codes() {
    // [Codes B.4] 9050 names no segment; without a HIRMS for the order its
    // outcome is unknown, so it is not reported as either.
    let set = codes(&[(9050, None), (9210, Some(4))]);
    assert_eq!(set.verdict(3), Verdict::Indeterminate);
}

#[test]
fn an_order_is_accepted_only_on_a_code_that_says_so() {
    // [Formals B.7.5.2] "Pro Auftrag (Segment) muss im Erfolgsfall genau eine
    // Erfolgsmeldung ... eingestellt werden"; a segment without codes takes
    // the success of an error-free message ("Zu nachgeordneten
    // syntaktischen Einheiten brauchen keine Meldungen rückgemeldet werden,
    // falls deren Code derselbe ist wie der der übergeordneten").
    let accepted: &[&[(u16, Option<u16>)]] = &[
        &[(10, None), (20, Some(3))],
        &[(3060, None), (3060, Some(3))],
        &[(10, None), (20, Some(4))],
        &[(9050, None), (20, Some(3)), (9210, Some(4))],
    ];
    for entries in accepted {
        assert_eq!(codes(entries).order_verdict(3), Verdict::Accepted, "{entries:?}");
    }
}

#[test]
fn an_order_without_a_code_that_accepts_it_is_in_doubt() {
    // [Formals B.7.5.2] "Das Senden einer Warnung ohne kombinierte Erfolgs-
    // bzw. Fehlermeldung ist nur für den Fall der Teilausführung sinnvoll, da
    // andererseits der Status des Auftrags (angenommen bzw. abgelehnt) nicht
    // eindeutig bestimmbar ist"; no code at all says nothing either.
    let in_doubt: &[&[(u16, Option<u16>)]] = &[
        &[],
        &[(3060, None)],
        &[(3060, None), (20, Some(4))],
        // 3040 "Es liegen weitere Informationen vor" [Codes B.3] continues a
        // list: it says nothing about an order.
        &[(3060, None), (3040, Some(3))],
        &[(9050, None), (9210, Some(4))],
        &[(10, None), (9210, Some(4))],
        &[(9000, None), (20, Some(3))],
        // 9050: some part of the message was processed; 9800 then only
        // says that the dialog ended [Codes B.4].
        &[(9050, None), (9800, None)],
    ];
    for entries in in_doubt {
        assert_eq!(codes(entries).order_verdict(3), Verdict::Indeterminate, "{entries:?}");
    }
}

#[test]
fn an_order_in_a_message_refused_as_a_whole_was_not_executed() {
    // [Formals B.7.5.2] "Bei Fehlermeldungen (Klasse 9) wird die zugehörige
    // syntaktische Einheit (Auftrag bzw. Nachricht) abgelehnt"; an error for
    // the order itself rejects it too.
    let rejected: &[&[(u16, Option<u16>)]] =
        &[&[(9110, None)], &[(9800, None)], &[(9110, None), (9800, None)], &[(9050, None), (9210, Some(3))]];
    for entries in rejected {
        assert_eq!(codes(entries).order_verdict(3), Verdict::Rejected, "{entries:?}");
    }
}

#[test]
fn a_success_the_message_contradicts_leaves_the_order_in_doubt() {
    // A code that accepts the order next to the refusal of its message:
    // neither can be relied on [Formals B.7.5.2, B.7.6].
    let set = codes(&[(9800, None), (20, Some(3))]);
    assert_eq!(set.order_verdict(3), Verdict::Indeterminate);
}
