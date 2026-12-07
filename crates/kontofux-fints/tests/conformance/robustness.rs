//! Robustness of every reader of untrusted bytes against mutated vectors:
//! the wire parser [Formals H.1], the message reader [Formals B.5 to B.8],
//! the segment decoders of the registry, the Base64 envelope of HTTPS
//! [PINTAN A], the engine's `receive` in the states of the golden
//! exchanges, the persisted state, challenges and store records, and the
//! photoTAN container.
//!
//! What is asserted is what ARCHITECTURE §15.1 and §17 promise for any
//! input: no panic, output within `Limits`, and whatever loads persists
//! again. The mutations are deterministic (`support::mutate`), so a failure
//! repeats; the coverage-guided search is the fuzz targets' (`fuzz/`).

use std::path::Path;

use kontofux_fints::blocking::Access;
use kontofux_fints::compat::{Conformance, Deviations};
use kontofux_fints::dialog::{Anonymous, Authenticated, Dialog, Login, Open, Transmit};
use kontofux_fints::limits::Limits;
use kontofux_fints::op::CreditTransfer;
use kontofux_fints::sca::{AnyChallenge, Challenge, MatrixCode, Step};
use kontofux_fints::setup::Setup;
use kontofux_fints::state::AccessState;
use kontofux_fints::store::{Generation, Record};
use kontofux_fints::transport::http;
use kontofux_fints::v3::message;
use kontofux_fints::v3::segment::{DecodeCx, registry};
use kontofux_fints::v3::wire;
use kontofux_fints_testkit::bank::{MockBank, Scenario};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;
use kontofux_fints_testkit::store::MemoryStore;

use crate::dialogs::{built, challenge, done, exchange, synchronised};
use crate::support::fixture::{Keyed, SequenceEntropy, credentials, env, setup};
use crate::support::mutate::{files, mutants, persisted_mutants};
use crate::support::wire::read_message;

/// Every raw FinTS message of `tests/vectors`.
fn messages() -> Vec<Vec<u8>> {
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors"), ".fints")
}

/// Fails when no mutant got past the reader: the test would prove nothing.
fn assert_not_vacuous(accepted: usize) {
    assert!(accepted > 0, "no mutant was accepted: the mutations are too destructive for this reader");
}

/// Small bounds, so that the mutants reach them.
fn limits() -> Limits {
    let mut limits = Limits::default();
    limits = limits.with_max_segments(32);
    limits = limits.with_max_elements(1_024);
    limits = limits.with_max_binary_len(4_096);
    limits = limits.with_max_message_len(64 * 1024);
    limits
}

#[test]
fn the_wire_parser_stays_within_its_limits_on_mutated_messages() {
    // [Formals H.1] tolerant parsing, ARCHITECTURE §4: linear, bounded.
    let limits = limits();
    let mut accepted = 0;
    for input in mutants(&messages(), 1, 16) {
        let Ok(parsed) = wire::parse(&input, &limits, &mut Deviations::new()) else { continue };
        accepted += 1;
        assert!(parsed.len() <= limits.max_segments());
        let elements: usize = parsed.segments().map(|segment| usize::from(segment.element_count())).sum();
        assert!(elements <= limits.max_elements());
        assert!(parsed.segments().all(|segment| segment.as_bytes().len() <= input.len()));
    }
    assert_not_vacuous(accepted);
}

#[test]
fn the_message_reader_and_the_trace_survive_mutated_messages() {
    // [Formals B.5 to B.8] header, tail, envelope, numbering, return codes.
    let limits = limits();
    let mut accepted = 0;
    for input in mutants(&messages(), 2, 16) {
        for conformance in [Conformance::Tolerant, Conformance::Strict] {
            let mut deviations = Deviations::new();
            let read = read_message(&input, &limits, conformance, &mut deviations, |_, incoming| {
                assert!(incoming.segments().count() <= limits.max_segments());
                let _ = incoming.feedback(&mut DecodeCx::new(conformance, &mut Deviations::new()));
            });
            accepted += usize::from(read.is_ok());
        }
        let _ = message::render(&input, &limits);
    }
    assert_not_vacuous(accepted);
}

#[test]
fn every_registered_decoder_survives_mutated_segments() {
    // Every segment version of the registry, tolerant and strict.
    let limits = limits();
    for input in mutants(&messages(), 3, 16) {
        let Ok(parsed) = wire::parse(&input, &limits, &mut Deviations::new()) else { continue };
        for segment in parsed.segments() {
            let known = registry::is_known(segment.head().id, segment.head().version);
            for conformance in [Conformance::Tolerant, Conformance::Strict] {
                let mut deviations = Deviations::new();
                let described = registry::describe(&segment, &mut DecodeCx::new(conformance, &mut deviations));
                assert_eq!(described.is_some(), known);
            }
        }
    }
}

#[test]
fn the_base64_envelope_never_decodes_beyond_its_bound() {
    // [PINTAN A]: over HTTPS the message travels in MIME Base64 (filter
    // function MIM of the Formals data dictionary).
    const MAX: usize = 2_048;
    let encoded: Vec<Vec<u8>> = messages().iter().map(|message| http::encode(message)).collect();
    for input in mutants(&encoded, 4, 16) {
        if let Ok(message) = http::decode(&input, MAX) {
            assert!(message.len() <= MAX && message.len() <= input.len());
        }
    }
}

/// Feeds every mutant of `answer` to the request `request` builds; a state
/// that the engine accepted persists again.
fn receive_mutants<F: Keyed>(
    state: &AccessState,
    answer: &[u8],
    seed: u64,
    request: impl Fn(&AccessState, &mut SequenceEntropy) -> Transmit<F>,
) {
    let mut accepted = 0;
    for input in mutants(&[answer.to_vec()], seed, 64) {
        let mut state = state.clone();
        let mut entropy = SequenceEntropy::new();
        let transmit = request(&state, &mut entropy);
        let credentials = credentials();
        if transmit.receive(&input, F::keys(&credentials), &mut state, &mut env(&mut entropy)).is_ok() {
            accepted += 1;
            assert_round_trip(&state);
        }
    }
    assert_not_vacuous(accepted);
}

fn assert_round_trip(state: &AccessState) {
    let bytes = state.to_bytes();
    assert_eq!(AccessState::from_bytes(&bytes).map(|loaded| loaded.to_bytes()).as_deref(), Ok(bytes.as_slice()));
}

/// The state after the golden anonymous dialog: BPD 12 [Formals C.5].
fn with_bpd() -> AccessState {
    let mut state = AccessState::new();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Anonymous>::open(&setup(), &state, &mut env(&mut entropy)));
    let request = vector!("dialogs/anonymous/01-init.request.fints");
    let opened = done(exchange(
        transmit,
        request,
        vector!("dialogs/anonymous/01-init.response.fints"),
        &mut state,
        &mut entropy,
    ));
    let transmit = built(opened.dialog.end(&mut env(&mut entropy)));
    let request = vector!("dialogs/anonymous/02-end.request.fints");
    done(exchange(transmit, request, vector!("dialogs/anonymous/02-end.response.fints"), &mut state, &mut entropy));
    state
}

fn login(state: &AccessState, entropy: &mut SequenceEntropy) -> Transmit<Open<Authenticated>> {
    built(Dialog::<Authenticated>::open(&setup(), state, &credentials(), &mut env(entropy)))
}

#[test]
fn the_engine_survives_mutated_answers_in_every_dialog_state() {
    // [Formals C.5, C.8], [PINTAN B.4.3.3, B.4.3.4, C.3.1]: whatever the
    // bank answers, `receive` returns a value or an error.
    receive_mutants(&AccessState::new(), vector!("dialogs/anonymous/01-init.response.fints"), 5, |state, entropy| {
        built(Dialog::<Anonymous>::open(&setup(), state, &mut env(entropy)))
    });
    receive_mutants(&with_bpd(), vector!("dialogs/sync/01-sync.response.fints"), 6, |state, entropy| {
        built(Dialog::synchronize(&setup(), state, &credentials(), &mut env(entropy)))
    });
    receive_mutants(&synchronised(912), vector!("dialogs/login_tan/01-init.response.fints"), 7, login);
    receive_mutants(&synchronised(913), vector!("dialogs/decoupled/01-init.response.fints"), 8, login);
    receive_mutants(&synchronised(912), vector!("business/tan-media/01-init.response.fints"), 9, |state, entropy| {
        built(Dialog::list_tan_media(&setup(), state, &credentials(), &mut env(entropy)))
    });
}

/// The challenge of the golden login with `method` (912 TAN, 913
/// decoupled).
fn login_challenge(method: u16) -> Challenge<Login> {
    let mut state = synchronised(method);
    let mut entropy = SequenceEntropy::new();
    let transmit = login(&state, &mut entropy);
    let answer = if method == 913 {
        vector!("dialogs/decoupled/01-init.response.fints")
    } else {
        vector!("dialogs/login_tan/01-init.response.fints")
    };
    challenge(transmit.receive(answer, &credentials(), &mut state, &mut env(&mut entropy)).unwrap())
}

#[test]
fn mutated_state_loads_completely_or_not_at_all() {
    // ARCHITECTURE §11: state bytes are untrusted input; loading is bounded
    // and never yields a partially loaded state.
    let corpus = [with_bpd().to_bytes(), synchronised(912).to_bytes()];
    let mut accepted = 0;
    for input in persisted_mutants(&corpus, 10, 64) {
        if let Ok(state) = AccessState::from_bytes(&input) {
            accepted += 1;
            assert_round_trip(&state);
        }
    }
    assert_not_vacuous(accepted);
}

#[test]
fn mutated_challenges_load_completely_or_not_at_all() {
    // ARCHITECTURE §10.3: a persisted challenge is untrusted input.
    let corpus = [login_challenge(912).to_bytes(), login_challenge(913).to_bytes()];
    let mut accepted = 0;
    for input in persisted_mutants(&corpus, 11, 64) {
        if let Ok(challenge) = Challenge::<Login>::from_bytes(&input) {
            accepted += 1;
            let again = challenge.to_bytes();
            assert_eq!(Challenge::<Login>::from_bytes(&again).map(|loaded| loaded.to_bytes()).as_ref(), Ok(&again));
        }
        if Challenge::<Login>::from_bytes(&input).is_ok() {
            assert!(AnyChallenge::from_bytes(&input).is_ok(), "what loads as a login challenge loads as any challenge");
        } else {
            let _ = AnyChallenge::from_bytes(&input);
        }
    }
    assert_not_vacuous(accepted);
}

#[test]
fn the_photo_tan_container_is_read_exactly_or_not_at_all() {
    // RESEARCH R 43: two 16-bit big-endian lengths, MIME type and image.
    let container = b"\x00\x09image/png\x00\x08\x89PNG\r\n\x1a\n".to_vec();
    assert!(MatrixCode::decode(&container).is_some());
    for input in mutants(&[container], 12, 256) {
        if let Some(code) = MatrixCode::decode(&input) {
            assert_eq!(code.mime_type().len() + code.image().len() + 4, input.len());
        }
    }
}

/// The record of a mock-bank run with a store: the state, the pending TAN
/// challenge of a transfer and the intent of the order (ARCHITECTURE §11.1).
fn mock_record() -> (Setup, Vec<u8>) {
    let bank = MockBank::new(Scenario::new());
    let store = MemoryStore::new();
    let mut access = Access::builder(bank.setup(), bank.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .store(store.clone())
        .load()
        .unwrap();
    let credentials = fixtures::credentials();
    assert!(matches!(access.synchronize(&credentials), Ok(Step::Done(_))));
    let method = access.state().tan_methods()[0].id();
    access.select_tan_method(method).unwrap();
    let Ok(Step::Done(_opening)) = access.open(&credentials) else { panic!("the mock bank logs in") };
    let transfer = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"))
        .with_reference(fixtures::order_ref(1));
    assert!(matches!(access.execute(&credentials, transfer), Ok(Step::Challenge(_))));
    (bank.setup(), store.record(bank.setup().access()).unwrap().into_bytes())
}

#[test]
fn a_mutated_store_record_loads_completely_or_not_at_all() {
    // ARCHITECTURE §11.1: the record a store returns is untrusted input; an
    // access loads it completely or fails with an error.
    let (setup, record) = mock_record();
    let mut accepted = 0;
    for input in persisted_mutants(&[record], 13, 1024) {
        let store = MemoryStore::new();
        store.put(setup.access(), Record::new(Generation::new(1), input));
        let Ok(access) =
            Access::builder(setup.clone(), ()).entropy(InsecureCountingEntropy::default()).store(store).load()
        else {
            continue;
        };
        accepted += 1;
        assert_round_trip(access.state());
        // The challenge section is kept as bytes and checked when it is
        // used: a damaged one fails to downcast instead of failing the
        // whole record (and with it the intents of orders in doubt).
        if let Some(pending) = access.pending_challenge() {
            let _ = pending.reference();
            let _ = pending.downcast::<CreditTransfer>();
        }
    }
    assert_not_vacuous(accepted);
}
