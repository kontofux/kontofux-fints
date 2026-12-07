//! Reading what real banks send: tolerant where the data stays usable,
//! never silently incomplete (docs/API.md §5, §10 items 6 and 8).

use kontofux_fints::Error;
use kontofux_fints::compat::{Conformance, DeviationKind};
use kontofux_fints::error::ProtocolError;
use kontofux_fints::feedback::{Diagnostic, Incomplete, Reply, ReturnCode};
use kontofux_fints::op::{Accounts, Balance};
use kontofux_fints::sca::Step;
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::MemoryStore;
use kontofux_fints::types::SegmentId;
use kontofux_fints_testkit::bank::{
    At, MockAccount, MockBalance, MockBank, MockTanMethod, Reshape, Scenario, Target, Transaction,
};
use kontofux_fints_testkit::fixtures;

use crate::support::flow::{self, done, session, tan, transfer};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_stray_byte_in_a_return_text_is_a_deviation_not_an_unreadable_answer,
    a_stray_byte_in_a_return_text_is_refused_strictly,
    a_challenge_with_a_line_break_and_a_euro_sign_is_shown,
    a_return_code_without_its_text_is_kept,
    a_return_code_segment_that_does_not_decode_still_gives_its_codes,
    a_result_segment_without_its_reference_is_the_answer_of_the_one_request,
    a_result_segment_with_a_foreign_reference_is_the_answer_of_the_one_request,
    a_statement_answer_without_data_or_3010_is_no_empty_page,
    a_cut_without_a_continuation_point_is_incomplete_not_the_end,
    an_unreadable_account_is_left_out_and_the_reply_incomplete,
    accounts_cut_by_the_bank_continue_on_the_next_page,
);

const HKSAL: SegmentId = SegmentId::from_static("HKSAL");
const HIRMS: SegmentId = SegmentId::from_static("HIRMS");
const HITAN: SegmentId = SegmentId::from_static("HITAN");
const HISAL: SegmentId = SegmentId::from_static("HISAL");
const HKSPA: SegmentId = SegmentId::from_static("HKSPA");
const HISPA: SegmentId = SegmentId::from_static("HISPA");

/// A scenario with one balance whose answer `edits` reshape.
fn balance_answer(edits: impl IntoIterator<Item = Reshape>) -> Scenario {
    let balance = MockBalance::new(fixtures::iban(fixtures::IBAN), fixtures::euros(100), fixtures::date(1, 2));
    Scenario::new().balance(balance).reshape(At::Transaction(Transaction::Balance), edits)
}

/// A return code for `HKSAL` whose text carries a Windows-1252 euro sign,
/// a tab and a line break, as banks write them.
fn odd_return_text() -> Vec<Reshape> {
    vec![
        Reshape::add(Target::Segment(HKSAL), ReturnCode::new(3997).unwrap()),
        Reshape::Bytes {
            segment: HIRMS,
            find: b"Testszenarios".to_vec(),
            replace: b"Test \x80\t\r\nszenarios".to_vec(),
        },
    ]
}

/// An access set up and logged in at `bank` in `conformance` mode.
fn session_in<F: Flavour>(bank: &MockBank, conformance: Conformance) -> F::Access<MemoryStore> {
    let setup = Setup::builder(fixtures::bank_code(), fixtures::user())
        .product(fixtures::product())
        .conformance(conformance)
        .build()
        .unwrap();
    let mut access = F::build(setup, bank, AccessState::new());
    flow::set_up(&mut access);
    flow::login(&mut access);
    access
}

fn balance<F: Flavour>(access: &mut F::Access<MemoryStore>) -> Result<Reply<kontofux_fints::op::Balances>, Error> {
    flow::run(access, Balance::of(fixtures::account()))
}

fn a_stray_byte_in_a_return_text_is_a_deviation_not_an_unreadable_answer<F: Flavour>() {
    let bank = MockBank::new(balance_answer(odd_return_text()));
    let mut access = session_in::<F>(&bank, Conformance::Tolerant);

    let reply = balance::<F>(&mut access).expect("the answer is readable");

    let feedback = reply.feedback().find(ReturnCode::new(3997).unwrap()).expect("the code is kept");
    assert_eq!(feedback.text(), "Rueckmeldung des Test €\t\r\nszenarios.");
    assert!(reply.deviations().iter().any(|deviation| deviation.kind() == DeviationKind::InvalidCharacter));
}

fn a_stray_byte_in_a_return_text_is_refused_strictly<F: Flavour>() {
    let bank = MockBank::new(balance_answer(odd_return_text()));
    let mut access = session_in::<F>(&bank, Conformance::Strict);

    let error = balance::<F>(&mut access).unwrap_err();

    assert!(matches!(error, Error::Protocol(ProtocolError::Unreadable(_))), "{error:?}");
}

fn a_challenge_with_a_line_break_and_a_euro_sign_is_shown<F: Flavour>() {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "smsTAN").challenge_text("Betrag EUR an Empfaenger");
    let edit = Reshape::Bytes { segment: HITAN, find: b"EUR an".to_vec(), replace: b"\x80\r\nan".to_vec() };
    let scenario = Scenario::new().tan_method(method).reshape(At::Transaction(Transaction::CreditTransfer), [edit]);
    let (_bank, mut access) = session::<F>(scenario);

    let challenge = tan(access.execute(&fixtures::credentials(), transfer(1)));

    assert_eq!(challenge.prompt().text(), "Betrag €\r\nan Empfaenger");
    drop(done(access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan()))));
}

/// The balance's answer with the scenario's return text replaced by
/// `replace`, read tolerantly.
fn balance_with_return_text<F: Flavour>(replace: &[u8]) -> Reply<kontofux_fints::op::Balances> {
    let edits = vec![
        Reshape::add(Target::Segment(HKSAL), ReturnCode::new(3997).unwrap()),
        Reshape::Bytes { segment: HIRMS, find: b"Rueckmeldung des Testszenarios.".to_vec(), replace: replace.to_vec() },
    ];
    let bank = MockBank::new(balance_answer(edits));
    let mut access = session_in::<F>(&bank, Conformance::Tolerant);
    balance::<F>(&mut access).expect("the answer is readable")
}

fn kinds(reply: &Reply<kontofux_fints::op::Balances>) -> Vec<DeviationKind> {
    reply.deviations().iter().map(|deviation| deviation.kind()).collect()
}

fn a_return_code_without_its_text_is_kept<F: Flavour>() {
    // [Formals G] the text is M; the code is what matters.
    let reply = balance_with_return_text::<F>(b"");

    assert_eq!(reply.feedback().find(ReturnCode::new(3997).unwrap()).map(|feedback| feedback.text()), Some(""));
    assert!(kinds(&reply).contains(&DeviationKind::MissingMandatory));
}

fn a_return_code_segment_that_does_not_decode_still_gives_its_codes<F: Flavour>() {
    // Eleven parameters where [Formals G] allows ten: the segment does not
    // decode, its codes are still read.
    let reply = balance_with_return_text::<F>(b"Text:1:2:3:4:5:6:7:8:9:10:11");

    assert!(reply.feedback().find(ReturnCode::new(3997).unwrap()).is_some());
    assert!(kinds(&reply).contains(&DeviationKind::UndecodableSegment));
}

fn a_result_segment_without_its_reference_is_the_answer_of_the_one_request<F: Flavour>() {
    // [Formals B.7.3] the reference is mandatory; HypoVereinsbank leaves it
    // out (phpFinTS #572). The request carried one business transaction,
    // so the segment is its answer.
    let bank = MockBank::new(balance_answer([Reshape::Unreferenced(HISAL)]));
    let mut access = session_in::<F>(&bank, Conformance::Tolerant);

    let reply = balance::<F>(&mut access).expect("the balance is read");

    assert_eq!(reply.value().booked().amount().value, fixtures::euros(100).value);
    assert!(kinds(&reply).contains(&DeviationKind::MissingReferenceSegment));
}

fn a_result_segment_with_a_foreign_reference_is_the_answer_of_the_one_request<F: Flavour>() {
    // A data segment that refers to another segment number (the HKTAN of
    // the first step after a TAN, python-fints): the request carried one
    // business transaction, so it is its answer, reported as a deviation,
    // never skipped silently.
    let bank = MockBank::new(balance_answer([Reshape::Referenced { segment: HISAL, number: 99 }]));
    let mut access = session_in::<F>(&bank, Conformance::Tolerant);

    let reply = balance::<F>(&mut access).expect("the balance is read");

    assert_eq!(reply.value().booked().amount().value, fixtures::euros(100).value);
    assert!(kinds(&reply).contains(&DeviationKind::MissingReferenceSegment));
}

fn a_statement_answer_without_data_or_3010_is_no_empty_page<F: Flavour>() {
    // [Codes B.3] 3010 "Nicht verfügbar" says there are no entries; an
    // answer without the data segment and without it is no fact "no
    // transactions".
    use kontofux_fints::op::Statement;
    use kontofux_fints_testkit::bank::MockStatement;
    let statement = MockStatement::mt940(fixtures::iban(fixtures::IBAN), fixtures::statement_pages(1));
    let omitted = [Reshape::Omit(SegmentId::from_static("HIKAZ"))];
    let scenario = Scenario::new().statement(statement).reshape(At::Transaction(Transaction::StatementMt940), omitted);
    let (_bank, mut access) = session::<F>(scenario);

    let error = flow::run(&mut access, Statement::of(fixtures::account())).unwrap_err();

    assert!(matches!(error, Error::Protocol(ProtocolError::MissingSegment(_))), "{error:?}");
}

/// The two test accounts, whose list `edits` reshape.
fn accounts_answer(edits: impl IntoIterator<Item = Reshape>) -> Scenario {
    let accounts = vec![
        MockAccount::new(fixtures::iban(fixtures::IBAN), fixtures::HOLDER),
        MockAccount::new(fixtures::iban(fixtures::SECOND_IBAN), fixtures::HOLDER),
    ];
    Scenario::new().accounts(accounts).reshape(At::Transaction(Transaction::Accounts), edits)
}

fn a_cut_without_a_continuation_point_is_incomplete_not_the_end<F: Flavour>() {
    // [Formals B.6.3] 3040 carries the "Aufsetzpunkt"; without one the
    // rest cannot be asked for, which the reply says.
    let cut = Reshape::add(Target::Segment(HKSPA), ReturnCode::TOUCHDOWN);
    let (_bank, mut access) = session::<F>(accounts_answer([cut]));

    let reply = done(access.execute(&fixtures::credentials(), Accounts::all()));

    assert_eq!(reply.touchdown(), None);
    assert_eq!(reply.diagnostics(), [Diagnostic::Incomplete(Incomplete::CutWithoutContinuation)]);
}

fn an_unreadable_account_is_left_out_and_the_reply_incomplete<F: Flavour>() {
    // One `ktz` whose "Kontoverwendung SEPA" is no `jn`: the other account
    // is read, the list is marked incomplete.
    let second = format!("J:{}", fixtures::SECOND_IBAN);
    let broken = Reshape::Bytes {
        segment: HISPA,
        find: second.clone().into_bytes(),
        replace: format!("X{}", &second[1..]).into_bytes(),
    };
    let (_bank, mut access) = session::<F>(accounts_answer([broken]));

    let reply = done(access.execute(&fixtures::credentials(), Accounts::all()));

    let ibans: Vec<_> =
        reply.value().iter().filter_map(|account| account.reference().iban()).map(|iban| iban.as_str()).collect();
    assert_eq!(ibans, [fixtures::IBAN]);
    assert!(kinds_of(reply.deviations()).contains(&DeviationKind::UnreadableEntry));
    assert_eq!(reply.diagnostics(), [Diagnostic::Incomplete(Incomplete::EntriesLeftOut { segment: HISPA, count: 1 })]);
}

fn accounts_cut_by_the_bank_continue_on_the_next_page<F: Flavour>() {
    // [Messages C.10.1.5] HKSPA 3 has "Aufsetzpunkt": a cut list goes on
    // in the next request.
    let cut =
        Reshape::Add { to: Target::Segment(HKSPA), code: ReturnCode::TOUCHDOWN, parameters: vec!["P2".to_owned()] };
    let (_bank, mut access) = session::<F>(accounts_answer([cut]));
    let credentials = fixtures::credentials();

    let mut pages = access.pages(&credentials, Accounts::all());
    let mut touchdowns = Vec::new();
    while let Some(page) = F::Access::<MemoryStore>::next_page(&mut pages) {
        match page.expect("a page") {
            Step::Done(reply) => touchdowns.push(reply.touchdown().map(|touchdown| touchdown.as_str().to_owned())),
            Step::Challenge(challenge) => panic!("no challenge expected: {challenge:?}"),
        }
    }

    assert_eq!(touchdowns, [Some("P2".to_owned()), None]);
}

fn kinds_of(deviations: &[kontofux_fints::compat::Deviation]) -> Vec<DeviationKind> {
    deviations.iter().map(|deviation| deviation.kind()).collect()
}
