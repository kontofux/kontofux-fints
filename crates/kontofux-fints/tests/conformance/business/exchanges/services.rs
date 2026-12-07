//! The account services as whole transactions through the sans-IO engine,
//! byte for byte against `tests/vectors/services/` (described in its
//! README): an electronic statement as PDF with its acknowledgement
//! [Messages C.2.5.2, C.9.4], the statement overview [Messages
//! C.2.1.1.4.3], a PIN change with a TAN and the dialog end with the new
//! PIN [PINTAN C.1.1, B.4.3.1.1], a mobile phone registered and activated
//! [PINTAN C.3.4], and a TAN generator synchronised in a dialog of its own
//! [PINTAN B.4.3.1.4, C.3.3].
//!
//! The world is that of [`super`] with BPD version 22 ([`services_bank`]).

use kontofux_fints::dialog::{Authenticated, Dialog, Progress};
use kontofux_fints::op::{
    AcknowledgeStatements, ActivateMobile, ChangePin, ElectronicStatements, PayloadFormat, ReceiptStatus,
    RegisterMobile, StatementOverview, SynchronizeTanGenerator,
};
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;
use kontofux_fints::types::DocumentId;
use kontofux_fints::types::{Pin, Tan, TanMediumName, TanMethodId};

use super::{Session, account, fetch_bpd, synchronize, tan_challenge};
use crate::business::values::{BIC, IBAN, date, time};
use crate::dialogs::{built, codes, done, exchange};
use crate::support::fixture::{SequenceEntropy, credentials, env, setup};
use crate::support::wire::assert_wire_eq;

/// The PDF of the scenario (synthetic).
const PDF: &[u8] = b"%PDF-1.7\n% synthetic statement 11\n%%EOF\n";

/// The new PIN of the PIN change.
const NEW_PIN: &str = "54321";

/// Logged in at the bank of the account services (BPD 22), as
/// [`super::plain_bank`] is at BPD 20.
fn services_bank() -> Session {
    let mut state = AccessState::new();
    fetch_bpd(&mut state, vector!("services/bank/01-bpd.response.fints"));
    synchronize(&mut state, vector!("services/bank/02-sync.request.fints"));
    state.select_tan_method(TanMethodId::new(912).unwrap()).unwrap();
    let mut entropy = SequenceEntropy::new();
    let transmit = built(Dialog::<Authenticated>::open(&setup(), &state, &credentials(), &mut env(&mut entropy)));
    let opened = done(exchange(
        transmit,
        vector!("services/bank/03-login.request.fints"),
        vector!("services/bank/03-login.response.fints"),
        &mut state,
        &mut entropy,
    ));
    Session { state, dialog: Some(opened.dialog), entropy }
}

fn medium() -> TanMediumName {
    TanMediumName::new("Mein Handy").unwrap()
}

#[test]
fn a_pdf_statement_is_fetched_and_acknowledged_in_the_next_message() {
    // [Messages C.2.5.2] HKEKP 2 without a number asks for every statement
    // not fetched yet; HIEKP 2 carries the PDF (HIEKPS: "base64 kodiert" N)
    // with its description. [Messages C.9.4] "Quittierung benötigt" J in
    // HIEKPS: HKQTG with the Quittungscode goes into the very next message.
    let mut session = services_bank();
    let progress = session.execute(
        ElectronicStatements::pdf(account()),
        vector!("services/statement-pdf/02-ekp.request.fints"),
        vector!("services/statement-pdf/02-ekp.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 3076, 20]);
    let [statement] = reply.value().as_slice() else { panic!("expected one statement, got {}", reply.value().len()) };
    assert_eq!(statement.format(), &PayloadFormat::Pdf);
    assert_eq!(statement.document().bytes(), PDF);
    assert_eq!(statement.period(), Some((date(2026, 11, 1), Some(date(2026, 11, 30)))));
    assert_eq!(statement.created(), Some(date(2026, 12, 1)));
    assert_eq!((statement.number(), statement.year()), (Some(11), Some(2026)));
    assert_eq!(statement.iban().map(|iban| iban.as_str()), Some(IBAN));
    assert_eq!(statement.bic().map(|bic| bic.as_str()), Some(BIC));
    assert_eq!(statement.names(), ["Erika Mustermann"]);
    assert_eq!(statement.file_name(), Some("Kontoauszug_2026_11.pdf"));
    let receipt = statement.receipt().expect("HIEKPS requires an acknowledgement");
    assert_eq!(receipt.code(), Some(b"QTG-2026-11".as_slice()));

    let acknowledge = AcknowledgeStatements::of(reply.value()).expect("one statement to acknowledge");
    let progress = session.execute(
        acknowledge,
        vector!("services/statement-pdf/03-qtg.request.fints"),
        vector!("services/statement-pdf/03-qtg.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
}

#[test]
fn the_overview_lists_statements_by_number_and_by_document_id() {
    // [Messages C.2.1.1.4.3] HKKAU 3 (HIPINS: no TAN); one HIKAU per
    // statement, with Quittierung 2 (open) and 1 (acknowledged).
    let mut session = services_bank();
    let progress = session.execute(
        StatementOverview::of(account()),
        vector!("services/statement-overview/02-kau.request.fints"),
        vector!("services/statement-overview/02-kau.response.fints"),
    );
    let reply = session.accepted(progress);
    let [open, acknowledged] = reply.value().as_slice() else { panic!("expected two summaries") };
    assert_eq!((open.number(), open.year(), open.document_id()), (Some(11), Some(2026), None));
    assert_eq!(open.receipt(), ReceiptStatus::Open);
    assert!(open.is_fetchable());
    assert_eq!(open.created(), Some((date(2026, 12, 1), Some(time(8, 0, 0)))));
    assert_eq!(open.creation(), Some("Internet"));
    assert_eq!(
        (acknowledged.number(), acknowledged.document_id().map(DocumentId::as_str)),
        (None, Some("DOC-2026-10"))
    );
    assert_eq!(acknowledged.receipt(), ReceiptStatus::Acknowledged);
}

#[test]
fn a_pin_change_is_authorised_with_the_old_pin_and_ended_with_the_new() {
    // [PINTAN C.1.1] HKPAE carries the new PIN, the signature tail the old
    // one; HIPINS HKPAE:J, so HKTAN process 4 goes with it and the bank asks
    // for a TAN (0030) [PINTAN B.4.3.1.1]. The TAN is signed with the old
    // PIN; after 0020 "PIN geändert" the dialog is ended at once, signed with
    // the new PIN, the valid one now.
    let mut session = services_bank();
    let new_pin = Pin::new(NEW_PIN.to_owned());
    let progress = session.execute(
        ChangePin::new(&new_pin),
        vector!("services/pin-change/02-pae.request.fints"),
        vector!("services/pin-change/02-pae.response.fints"),
    );
    let challenge = tan_challenge(progress);
    let progress = session.answer(
        challenge,
        vector!("services/pin-change/03-tan.request.fints"),
        vector!("services/pin-change/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);

    let new_credentials = Credentials::from(new_pin);
    let dialog = session.dialog.take().expect("the dialog after the change");
    let transmit = built(dialog.end(&new_credentials, &mut env(&mut session.entropy)));
    assert_wire_eq(transmit.request(), vector!("services/pin-change/04-end.request.fints"));
    let progress = transmit
        .receive(
            vector!("services/pin-change/04-end.response.fints"),
            &new_credentials,
            &mut session.state,
            &mut env(&mut session.entropy),
        )
        .unwrap();
    let Progress::Done(ended) = progress;
    assert_eq!(codes(ended.feedback()), [100]);
}

#[test]
fn a_mobile_phone_is_registered_with_a_tan_and_activated_with_its_code() {
    // [PINTAN C.3.4.1.1] HKMTR: HIMTRS supports the consent to contact, so
    // the element is mandatory and the request says N (its meaning when
    // absent); HIPINS HKMTR:J. The bank answers 3939: the code was sent by
    // SMS. [PINTAN C.3.4.2.1] HKMTF with the code, no TAN (HKMTF:N).
    let mut session = services_bank();
    let progress = session.execute(
        RegisterMobile::new(medium(), "01701234567"),
        vector!("services/mobile/02-mtr.request.fints"),
        vector!("services/mobile/02-mtr.response.fints"),
    );
    let challenge = tan_challenge(progress);
    let progress = session.answer(
        challenge,
        vector!("services/mobile/03-tan.request.fints"),
        vector!("services/mobile/03-tan.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20, 3939]);
    assert!(reply.value().activation_required());

    let progress = session.execute(
        ActivateMobile::new(medium(), "ACT-4711"),
        vector!("services/mobile/04-mtf.request.fints"),
        vector!("services/mobile/04-mtf.response.fints"),
    );
    let reply = session.accepted(progress);
    assert_eq!(codes(reply.feedback()), [10, 20]);
}

#[test]
fn a_tan_generator_is_synchronised_in_a_dialog_of_its_own() {
    // [PINTAN B.4.3.1.4] "Als Segmentkennung in HKTAN wird der Wert HKTSY
    // eingestellt"; the bank exempts the initialisation (3076) and asks for
    // the synchronisation (3931). [PINTAN C.3.3] HKTSY alone in the next
    // message (HIPINS HKTSY:N), then the dialog is ended.
    let session = services_bank();
    let mut state = session.state;
    let mut entropy = SequenceEntropy::new();
    let sync = SynchronizeTanGenerator::new(12345, Tan::new("987654".to_owned()));
    let transmit = built(Dialog::open_for(&sync, &setup(), &state, &credentials(), &mut env(&mut entropy)));
    let opened = done(exchange(
        transmit,
        vector!("services/generator-sync/01-init.request.fints"),
        vector!("services/generator-sync/01-init.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(opened.reply.feedback()), [10, 3076, 3931]);

    let transmit = opened
        .dialog
        .execute(sync, &state, &credentials(), &mut env(&mut entropy))
        .unwrap_or_else(|refused| panic!("refused: {:?}", refused.error()));
    let executed = done(exchange(
        transmit,
        vector!("services/generator-sync/02-tsy.request.fints"),
        vector!("services/generator-sync/02-tsy.response.fints"),
        &mut state,
        &mut entropy,
    ));
    let reply = executed.outcome.expect("synchronised");
    assert_eq!(codes(reply.feedback()), [10, 20]);

    let transmit = built(executed.dialog.end(&credentials(), &mut env(&mut entropy)));
    let ended = done(exchange(
        transmit,
        vector!("services/generator-sync/03-end.request.fints"),
        vector!("services/generator-sync/03-end.response.fints"),
        &mut state,
        &mut entropy,
    ));
    assert_eq!(codes(ended.feedback()), [100]);
}
