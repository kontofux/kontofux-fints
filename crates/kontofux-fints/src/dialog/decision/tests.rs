//! The decision table, row by row.
//!
//! Requests are numbered as the engine sends them: `HKVPP` 3, the order
//! `HKCCS` 4 and `HKTAN` 5 [VOP E.8.1 (1)]; `HKIDN` 3 in an
//! initialisation.

use super::*;
use crate::feedback::Feedback;

const PAYEE: u16 = 3;
const ORDER: u16 = 4;
const HKTAN: u16 = 5;

/// A message's return codes: `(code, None)` for `HIRMG`, `(code, Some(n))`
/// for the `HIRMS` of customer segment `n`.
type Codes<'a> = &'a [(u16, Option<u16>)];

fn codes(entries: Codes<'_>) -> FeedbackSet {
    entries
        .iter()
        .map(|&(value, segment)| {
            let scope = segment.map_or(Scope::Message, |number| Scope::Segment { number });
            Feedback::new(ReturnCode::new(value).unwrap(), scope, "Text")
        })
        .collect()
}

/// An order with `HKTAN` process 4, no payee check, no `HITAN`.
fn order(feedback: &FeedbackSet) -> Facts<'_> {
    Facts {
        feedback,
        asked: Asked::Order,
        segments: &[ORDER],
        hktan: Some(HKTAN),
        payee_segment: None,
        hitan: Hitan::Absent,
        payee: Payee::Continue,
        payee_settled: true,
        decoupled_method: false,
        result: false,
    }
}

fn decide_order(entries: Codes<'_>) -> Decision {
    decide(&order(&codes(entries)))
}

#[test]
fn a_challenge_code_on_any_segment_is_a_demand_never_a_success() {
    // [PINTAN B.6.1] 0030 answers "die Einreichung einer Auftragsnachricht
    // bei Prozessvariante 2" without naming the segment; [Codes B.1] gives
    // "Auftrag" as its reference. Consorsbank puts 0030 and 3955 on the
    // order segment, 3955 of the login on HKIDN.
    let tan = Decision::Challenge(Demanded::Tan);
    let decoupled = Decision::Challenge(Demanded::Decoupled);
    let cases: &[(Codes<'_>, Decision)] = &[
        (&[(10, None), (30, Some(HKTAN))], tan),
        (&[(10, None), (30, Some(ORDER))], tan),
        (&[(30, None)], tan),
        (&[(10, None), (30, Some(ORDER)), (3955, Some(ORDER))], decoupled),
        (&[(10, None), (3955, Some(3))], decoupled),
        (&[(3060, None), (30, Some(HKTAN))], tan),
    ];
    for (entries, expected) in cases {
        assert_eq!(decide_order(entries), *expected, "{entries:?}");
    }
}

#[test]
fn a_hitan_with_a_real_order_reference_is_a_demand() {
    // [PINTAN B.4.3.3 (A)] without strong authentication the bank answers
    // with the fillers "noref" and "nochallenge"; a real reference means the
    // order waits for its authorisation.
    let feedback = codes(&[(10, None)]);
    let mut facts = order(&feedback);
    facts.hitan = Hitan::Reference;
    assert_eq!(decide(&facts), Decision::Challenge(Demanded::Tan));
    facts.decoupled_method = true;
    assert_eq!(decide(&facts), Decision::Challenge(Demanded::Decoupled), "the method says how it is approved");

    let exempt = codes(&[(10, None), (20, Some(ORDER)), (3076, Some(HKTAN))]);
    let mut facts = order(&exempt);
    facts.hitan = Hitan::Reference;
    assert_eq!(decide(&facts), Decision::Executed, "3076 exempts whatever HITAN says");
}

#[test]
fn a_tan_code_with_a_decoupled_method_is_an_approval() {
    // [PINTAN B.4.2.2.1] step 1a: a decoupled method may be answered with
    // 0030 alone; the method ("DK-TAN-Verfahren") says how it is approved.
    let feedback = codes(&[(10, None), (30, Some(HKTAN))]);
    let mut facts = order(&feedback);
    facts.decoupled_method = true;
    assert_eq!(decide(&facts), Decision::Challenge(Demanded::Decoupled));
}

#[test]
fn a_void_hktan_is_never_executed() {
    // [VOP E.8.1 (5)] 3945: "der eingereichte HKTAN ist ungültig", the order
    // is not executed; Commerzbank puts the code on another segment.
    for entries in [&[(10, None), (3945, Some(HKTAN))][..], &[(10, None), (3945, Some(ORDER))], &[(3945, None)]] {
        assert_eq!(decide_order(entries), Decision::Rejected, "{entries:?}");
    }
}

#[test]
fn an_order_with_hktan_is_accepted_only_on_a_code_that_says_so() {
    // [Formals B.7.5.2] "Pro Auftrag (Segment) muss im Erfolgsfall genau eine
    // Erfolgsmeldung ... eingestellt werden"; [PINTAN B.6.1] 3076.
    let executed: &[Codes<'_>] = &[
        &[(10, None), (20, Some(ORDER))],
        &[(10, None), (20, Some(HKTAN))],
        &[(10, None), (3076, Some(HKTAN))],
        &[(3060, None), (20, Some(ORDER)), (3076, Some(HKTAN))],
    ];
    for entries in executed {
        assert_eq!(decide_order(entries), Decision::Executed, "{entries:?}");
    }
    let open: &[Codes<'_>] = &[&[(10, None)], &[(3060, None)], &[(9050, None)], &[]];
    for entries in open {
        assert_eq!(decide_order(entries), Decision::InDoubt(DoubtReason::AnswerOpen), "{entries:?}");
    }
}

#[test]
fn an_order_without_hktan_takes_the_success_of_an_error_free_message() {
    // [Formals B.7.5.2] "Zu nachgeordneten syntaktischen Einheiten brauchen
    // keine Meldungen rückgemeldet werden, falls deren Code derselbe ist".
    let feedback = codes(&[(10, None)]);
    let facts = Facts { hktan: None, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Executed);
}

#[test]
fn an_order_without_hktan_the_bank_wants_authorised_is_not_executed() {
    // The message is received well (0010) and the bank waits for a TAN or an
    // approval the request had no HKTAN for: nothing was executed yet.
    for code in [30, 3955, 3956, 3945] {
        for scope in [Some(ORDER), None] {
            let feedback = codes(&[(10, None), (code, scope)]);
            let facts = Facts { hktan: None, ..order(&feedback) };
            assert_eq!(decide(&facts), Decision::InDoubt(DoubtReason::AnswerOpen), "{code} {scope:?}");
        }
        // A success for the order itself still says that it was executed.
        let feedback = codes(&[(10, None), (code, None), (20, Some(ORDER))]);
        let facts = Facts { hktan: None, ..order(&feedback) };
        assert_eq!(decide(&facts), Decision::Executed, "{code}");
    }
}

#[test]
fn an_order_the_bank_has_no_entry_for_needs_a_success_of_its_own() {
    // [Messages C.9.1.3, C.9.1.4] 3010 "Es liegen keine Einträge vor" in the
    // answer to a change or deletion: a warning, which says nothing was done.
    let open = Decision::InDoubt(DoubtReason::AnswerOpen);
    let without = |entries: Codes<'_>| {
        let feedback = codes(entries);
        decide(&Facts { hktan: None, ..order(&feedback) })
    };
    for scope in [Some(ORDER), None] {
        assert_eq!(without(&[(10, None), (3010, scope)]), open, "{scope:?}");
        assert_eq!(decide_order(&[(10, None), (3010, scope), (3076, Some(HKTAN))]), open, "{scope:?}");
        assert_eq!(decide_order(&[(3060, None), (3010, scope), (3076, None)]), open, "{scope:?}");
        assert_eq!(decide_order(&[(10, None), (3010, scope), (20, Some(HKTAN))]), open, "{scope:?}");
        // The order's own success or result says what became of it.
        let done: Codes<'_> = &[(10, None), (3010, scope), (20, Some(ORDER))];
        assert_eq!((without(done), decide_order(done)), (Decision::Executed, Decision::Executed), "{scope:?}");
        let feedback = codes(&[(10, None), (3010, scope), (3076, Some(HKTAN))]);
        assert_eq!(decide(&Facts { result: true, ..order(&feedback) }), Decision::Executed, "{scope:?}");
    }
    // After the TAN the HKTAN carries the order.
    let answer = |entries: Codes<'_>| {
        let feedback = codes(entries);
        decide(&Facts { asked: Asked::TanAnswer { order: true }, segments: &[HKTAN], ..order(&feedback) })
    };
    assert_eq!(answer(&[(10, None), (3010, Some(HKTAN))]), open);
    // [Codes B.2] 0900 "TAN gültig", 0901 "PIN gültig" and 0090 "TAN OK" are
    // not about the order.
    for valid in [900, 901, 90] {
        for scope in [Some(HKTAN), None] {
            let nothing: Codes<'_> = &[(10, None), (valid, Some(HKTAN)), (3010, scope)];
            assert_eq!(answer(nothing), open, "{valid} {scope:?}");
            let done: Codes<'_> = &[(10, None), (valid, Some(HKTAN)), (20, Some(HKTAN)), (3010, scope)];
            assert_eq!(answer(done), Decision::Executed, "{valid} {scope:?}");
        }
    }
    assert_eq!(answer(&[(10, None), (900, Some(HKTAN))]), Decision::Executed, "without 3010 as before");
    assert_eq!(answer(&[(10, None), (20, Some(HKTAN))]), Decision::Executed);
    // For a request without an order it is the answer: nothing there.
    let feedback = codes(&[(10, None), (3010, Some(ORDER))]);
    assert_eq!(decide(&Facts { asked: Asked::Read, hktan: None, ..order(&feedback) }), Decision::Executed);
    // 3010 for another segment says nothing of the order.
    assert_eq!(without(&[(10, None), (3010, Some(PAYEE))]), Decision::Executed);
}

#[test]
fn an_order_without_hktan_but_with_an_open_payee_check_needs_a_code_of_its_own() {
    // The bank received the message well (0010) and may hold the order for
    // the check: until that is settled, only a success for the order says
    // that it was executed.
    let without = |entries: Codes<'_>, payee_settled| {
        let feedback = codes(entries);
        decide(&Facts { hktan: None, payee_segment: Some(PAYEE), payee_settled, ..order(&feedback) })
    };
    let open = Decision::InDoubt(DoubtReason::AnswerOpen);
    assert_eq!(without(&[(10, None), (3090, Some(PAYEE))], false), open);
    assert_eq!(without(&[(10, None)], false), open);
    assert_eq!(without(&[(10, None), (3090, Some(ORDER))], false), open, "a misplaced code accepts nothing");
    assert_eq!(without(&[(10, None), (3091, Some(PAYEE)), (10, Some(ORDER))], false), Decision::Executed);
    assert_eq!(without(&[(9050, None), (9010, Some(ORDER))], true), Decision::Rejected);

    // Settled, the error-free message needs no code per segment [Formals
    // B.7.5.2]: nothing deviates, or the request was the confirmation.
    assert_eq!(without(&[(10, None), (3091, Some(PAYEE)), (25, Some(PAYEE))], true), Decision::Executed);
    assert_eq!(without(&[(10, None), (20, Some(PAYEE))], true), Decision::Executed);
    assert_eq!(without(&[(10, None)], true), Decision::Executed);
    assert_eq!(without(&[(3060, None)], true), open, "a warning alone still accepts nothing");
}

#[test]
fn a_waived_tan_accepts_no_order_whose_payee_check_asks_for_a_decision() {
    // [VOP E.8.1 (2)] a bank that waives check and TAN says 3091 and 3076;
    // with 3090 instead the order may be held, whatever 3076 says.
    let with = |entries: Codes<'_>| {
        let feedback = codes(entries);
        decide(&Facts { payee_segment: Some(PAYEE), payee_settled: false, ..order(&feedback) })
    };
    let open = Decision::InDoubt(DoubtReason::AnswerOpen);
    assert_eq!(with(&[(10, None), (3090, Some(PAYEE)), (3076, Some(HKTAN))]), open);
    assert_eq!(with(&[(10, None), (3090, Some(PAYEE)), (3076, None)]), open);
    assert_eq!(with(&[(10, None), (3091, Some(PAYEE)), (3076, Some(HKTAN))]), Decision::Executed);
    let both = [(10, None), (3090, Some(PAYEE)), (3091, Some(PAYEE)), (3076, Some(HKTAN))];
    assert_eq!(with(&both), Decision::Executed);
    // A success for the order or its HKTAN says that it was executed.
    for number in [ORDER, HKTAN] {
        let entries = [(10, None), (3090, Some(PAYEE)), (3076, Some(HKTAN)), (20, Some(number))];
        assert_eq!(with(&entries), Decision::Executed, "{number}");
    }
}

#[test]
fn an_error_for_the_order_its_hktan_or_its_payee_check_rejects_it() {
    // [Formals B.7.5.2] combinations 5 to 8; the payee check's 9xxx
    // refuses the order it goes with [VOP C.10.7.1.1].
    let feedback = codes(&[(9050, None), (9210, Some(PAYEE))]);
    let facts = Facts { payee_segment: Some(PAYEE), ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Rejected);
    assert_eq!(decide_order(&[(9050, None), (9210, Some(ORDER))]), Decision::Rejected);
    assert_eq!(decide_order(&[(9050, None), (9210, Some(HKTAN))]), Decision::Rejected);
}

#[test]
fn status_indifferent_leaves_the_order_in_doubt() {
    // [Formals B.7.5.2] 9000 "Das Kundenprodukt darf den Auftrag
    // anschließend nicht erneut einreichen".
    for entries in [&[(9000, None)][..], &[(10, None), (9000, Some(ORDER)), (20, Some(HKTAN))]] {
        assert_eq!(decide_order(entries), Decision::InDoubt(DoubtReason::AnswerOpen), "{entries:?}");
    }
}

#[test]
fn the_order_verdict_runs_after_challenge_and_payee_check() {
    // A warning for the message (3060, [Codes B.3]) and no code for the
    // order are the normal answer to an order whose challenge or payee
    // decision follows [VOP E.8.1 (3), (4)].
    let feedback = codes(&[(3060, None), (25, Some(PAYEE)), (3091, Some(PAYEE)), (30, Some(HKTAN))]);
    let facts = Facts { payee_segment: Some(PAYEE), ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Challenge(Demanded::Tan));
    let feedback = codes(&[(3060, None), (3090, Some(PAYEE)), (3945, Some(HKTAN))]);
    let facts = Facts { payee_segment: Some(PAYEE), payee: Payee::Decide, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Payee);
}

#[test]
fn a_hard_refusal_wins_over_the_payee_check() {
    // Step 1 before step 2: an error for the order is final.
    let feedback = codes(&[(9050, None), (9210, Some(ORDER)), (3090, Some(PAYEE))]);
    let facts = Facts { payee_segment: Some(PAYEE), payee: Payee::Decide, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Rejected);
}

fn answer(feedback: &FeedbackSet) -> Facts<'_> {
    Facts { asked: Asked::TanAnswer { order: true }, segments: &[HKTAN], ..order(feedback) }
}

#[test]
fn a_tan_code_anywhere_in_the_answer_to_a_tan_is_a_wrong_tan() {
    // [Codes B.4] 9941 "TAN ungültig", 9943 "TAN bereits verbraucht", 9951
    // "Zeitüberschreitung"; the bank may refer them to the HKTAN, the
    // signature tail or the message.
    let cases = [
        (9941, Some(HKTAN), TanProblem::Wrong),
        (9941, Some(7), TanProblem::Wrong),
        (9943, None, TanProblem::AlreadyUsed),
        (9951, Some(HKTAN), TanProblem::TimedOut),
    ];
    for (code, segment, problem) in cases {
        let feedback = codes(&[(9050, None), (code, segment)]);
        assert_eq!(decide(&answer(&feedback)), Decision::WrongTan(problem), "{code}");
    }
    let accepted = codes(&[(10, None), (20, Some(HKTAN))]);
    assert_eq!(decide(&answer(&accepted)), Decision::Executed);
}

fn status(feedback: &FeedbackSet) -> Facts<'_> {
    Facts { asked: Asked::StatusRequest { order: true }, segments: &[HKTAN], hitan: Hitan::Filler, ..order(feedback) }
}

#[test]
fn a_status_request_is_pending_on_3956_or_on_an_answer_without_codes() {
    // [PINTAN B.4.2.2] 3956 while the approval is pending; Deutsche Bank
    // answers with warnings only until the user approved.
    for entries in [&[(10, None), (3956, Some(HKTAN))][..], &[(3956, None)], &[(3060, None)], &[]] {
        assert_eq!(decide(&status(&codes(entries))), Decision::Challenge(Demanded::Pending), "{entries:?}");
    }
    // 3045 (instant payment status open) is an answer [Codes B.3].
    let open = codes(&[(3060, None), (3045, Some(HKTAN))]);
    assert_ne!(decide(&status(&open)), Decision::Challenge(Demanded::Pending));
    let with_result = codes(&[(3060, None)]);
    assert_ne!(decide(&Facts { result: true, ..status(&with_result) }), Decision::Challenge(Demanded::Pending));
}

#[test]
fn a_status_request_is_settled_only_by_acceptance() {
    // [PINTAN B.4.2.2] the approval happens on the other device, not in the
    // status request: its refusal proves nothing.
    let accepted = codes(&[(10, None), (20, Some(HKTAN))]);
    assert_eq!(decide(&status(&accepted)), Decision::Executed);
    for entries in [&[(9050, None), (9210, Some(HKTAN))][..], &[(9050, None), (9951, Some(HKTAN))], &[(9000, None)]] {
        assert_eq!(decide(&status(&codes(entries))), Decision::InDoubt(DoubtReason::StatusUnknown), "{entries:?}");
    }
}

#[test]
fn a_read_whose_answer_is_open_is_undecided_not_rejected() {
    // docs/API.md §4.2: a request that is not an order maps every "answer
    // open" case to a protocol error.
    let feedback = codes(&[(9050, None)]);
    let facts = Facts { asked: Asked::Read, hktan: None, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Undecided);
    let feedback = codes(&[(9050, None), (9210, Some(ORDER))]);
    let facts = Facts { asked: Asked::Read, hktan: None, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Rejected);
}

#[test]
fn a_login_is_judged_by_its_demand_only() {
    // [PINTAN B.4.3.3] the initialisation's own refusal ends the dialog
    // (`answer::read`); 3955 on HKIDN is the login's approval
    // (Consorsbank).
    let feedback = codes(&[(3060, None), (3955, Some(3))]);
    let facts = Facts { asked: Asked::Init, segments: &[], ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Challenge(Demanded::Decoupled));
    let feedback = codes(&[(3060, None)]);
    let facts = Facts { asked: Asked::Init, segments: &[], ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Executed);
}

#[test]
fn an_acceptance_of_the_order_beside_an_error_elsewhere_is_never_a_rejection() {
    // [Formals B.7.5.2] "Auch wenn einzelne Aufträge einer Nachricht
    // inkorrekt sind, müssen andere korrekte Aufträge in derselben Nachricht
    // vom Kreditinstitut ausgeführt werden": an error for
    // the payee confirmation beside the TAN's acceptance.
    let feedback = codes(&[(9050, None), (9210, Some(PAYEE)), (20, Some(HKTAN))]);
    let facts = Facts { payee_segment: Some(PAYEE), ..answer(&feedback) };
    assert_eq!(decide(&facts), Decision::InDoubt(DoubtReason::AnswerOpen));
    let feedback = codes(&[(9050, None), (9210, Some(PAYEE)), (20, Some(ORDER))]);
    let facts = Facts { payee_segment: Some(PAYEE), ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::InDoubt(DoubtReason::AnswerOpen));
}

#[test]
fn warnings_alone_do_not_accept_an_order_with_hktan() {
    // [Formals B.7.5.2] "Das Senden einer Warnung ohne kombinierte Erfolgs-
    // bzw. Fehlermeldung ist nur für den Fall der Teilausführung sinnvoll";
    // payee-check and continuation codes never accept.
    let open: &[Codes<'_>] = &[
        &[(3060, None), (3060, Some(ORDER))],
        &[(10, None), (3090, Some(ORDER))],
        &[(10, None), (3093, Some(HKTAN))],
        &[(10, None), (3040, Some(ORDER))],
        &[(10, None), (25, Some(ORDER))],
    ];
    for entries in open {
        assert_eq!(decide_order(entries), Decision::InDoubt(DoubtReason::AnswerOpen), "{entries:?}");
    }
    let exempt = codes(&[(3060, None), (3076, Some(ORDER))]);
    assert_eq!(decide(&order(&exempt)), Decision::Executed, "3076 for any segment exempts");
}

#[test]
fn a_warning_beside_a_misplaced_payee_code_does_not_accept_an_order() {
    // The acceptance needs one code that is class 0 and accepts;
    // 0025 [VOP E.8.1] is class 0 but never accepts, 3060 accepts but is a
    // warning [Formals B.7.5.2].
    let entries = &[(3060, None), (3060, Some(ORDER)), (25, Some(ORDER))];

    assert_eq!(decide_order(entries), Decision::InDoubt(DoubtReason::AnswerOpen));
}

#[test]
fn an_acceptance_in_the_answer_to_a_challenge_is_never_a_new_challenge() {
    // [PINTAN B.6.1] 0030 answers the submission, [PINTAN B.4.2.2] "Alle
    // Rückmeldungen in der letzten Antwort beziehen sich auf den Auftrag
    // selbst": with an acceptance beside it, at most in doubt.
    for entries in
        [&[(10, None), (20, Some(HKTAN)), (30, Some(HKTAN))][..], &[(10, None), (20, Some(HKTAN)), (3955, None)]]
    {
        assert_eq!(decide(&answer(&codes(entries))), Decision::InDoubt(DoubtReason::AnswerOpen), "{entries:?}");
    }
}

#[test]
fn a_payee_decision_beside_a_started_approval_leaves_the_order_in_doubt() {
    // [VOP E.8.1] notes 3945 "bei Opt-Out mit Decoupled-Verfahren": a bank
    // that pushed the approval at once (3955) without voiding it may execute
    // on it; confirming the payee would send the order again.
    let feedback = codes(&[(3060, None), (3090, Some(PAYEE)), (3955, Some(HKTAN))]);
    let facts = Facts { payee_segment: Some(PAYEE), payee: Payee::Decide, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::InDoubt(DoubtReason::AnswerOpen));
    let voided = codes(&[(3060, None), (3090, Some(PAYEE)), (3955, Some(HKTAN)), (3945, Some(HKTAN))]);
    let facts = Facts { payee_segment: Some(PAYEE), payee: Payee::Decide, ..order(&voided) };
    assert_eq!(decide(&facts), Decision::Payee, "3945 voids the approval");
}

#[test]
fn an_exemption_for_any_segment_of_a_login_is_no_challenge() {
    // [PINTAN B.6.1] 3076; Consorsbank puts it on HKIDN.
    let feedback = codes(&[(10, None), (3076, Some(3))]);
    let facts = Facts { asked: Asked::Init, segments: &[], hitan: Hitan::Reference, ..order(&feedback) };
    assert_eq!(decide(&facts), Decision::Executed);
}

#[test]
fn a_repeated_approval_demand_in_a_status_answer_is_still_pending() {
    // [PINTAN B.4.2.2] "Maximale Anzahl Statusabfragen": an answer that
    // repeats 3955 must count as a poll like 3956.
    let feedback = codes(&[(10, None), (3955, Some(HKTAN))]);
    assert_eq!(decide(&status(&feedback)), Decision::Challenge(Demanded::Pending));
}
