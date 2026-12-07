//! [Formals B.7.6, C.1.3; HBCI B.3.2, B.4] A refusal of an order that
//! nothing authenticates: the bank's signature is missing although the
//! medium trusts a bank signing key, so the answer in clear text may come
//! from anyone on the way. It proves nothing about the order, which
//! therefore stays in doubt (docs/ARCHITECTURE.md §15.2), whatever its
//! codes say; what they suggest about the keys is kept as information.

use kontofux_fints::dialog::{Authenticated, Dialog, Progress};
use kontofux_fints::error::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::op::CreditTransfer;

use super::{Answer, BankSignature, bank_answer, bank_hnvsk, crypto};
use crate::business::exchanges::{account, document, plain_bank};
use crate::support::fixture::{SequenceEntropy, env, setup};
use crate::support::rah::{self, BANK_SIGNING};

const SESSION_KEY: [u8; 32] = [0x5A; 32];

/// A transfer sent in a RAH-10 dialog of a medium whose bank signs,
/// answered with the clear-text message `codes` without the bank's
/// signature: the error the engine reports.
fn order_refused_in_clear_text(codes: &str) -> Error {
    order_refused_in_clear_text_by(codes, true)
}

/// As [`order_refused_in_clear_text`], for a bank that signs or not.
fn order_refused_in_clear_text_by(codes: &str, bank_signs: bool) -> Error {
    let mut state = plain_bank().state;
    let (_, credentials) = rah::credentials(crypto(), Some(bank_signs));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    let signature = if bank_signs { BankSignature::By(BANK_SIGNING) } else { BankSignature::None };
    let opened = bank_answer(
        &["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", "HIRMS:{n}:2:3+0020::Dialoginitialisierung erfolgreich.'"],
        signature,
        bank_hnvsk(1, &SESSION_KEY),
    );
    let dialog = match transmit.receive(&opened, &credentials, &mut state, &mut env(&mut entropy)) {
        Ok(Progress::Done(opened)) => opened.dialog,
        other => panic!("expected the dialog, got {other:?}"),
    };
    let order = CreditTransfer::new(account(), document());
    let transmit = dialog
        .execute(order, &state, &credentials, &mut env(&mut entropy))
        .unwrap_or_else(|refused| panic!("the order was not built: {:?}", refused.error()));
    let content = vec![codes.as_bytes().to_vec()];
    let refusal =
        Answer { dialog: "DIALOG0002", number: 2, content, signature: BankSignature::None, encryption: None }.build();
    match transmit.receive(&refusal, &credentials, &mut state, &mut env(&mut entropy)) {
        Err(error) => error,
        Ok(progress) => panic!("expected the refusal, got {progress:?}"),
    }
}

#[test]
fn an_unauthenticated_9030_answering_an_order_leaves_it_in_doubt() {
    // [HBCI B.3.1.1.3] 9030 "Fehler bei Entschlüsselung" in clear text: from
    // the bank it would mean that it could not read the order, but unsigned
    // it may come from anyone, so the order is in doubt; that the bank's keys
    // may be outdated stays as a hint.
    let error =
        order_refused_in_clear_text("HIRMG:{n}:2+9800::Dialog abgebrochen.+9030::Fehler bei Entschluesselung.'");
    match error {
        Error::InDoubt(doubt) => {
            assert_eq!(doubt.security_hint(), Some(&SecurityError::BankKeysOutdated));
        }
        other => panic!("expected the order in doubt, got {other:?}"),
    }
}

#[test]
fn an_unauthenticated_double_submission_answering_an_order_leaves_it_in_doubt() {
    // [HBCI B.4; Codes 9390 "Doppeleinreichung"] unsigned, it does not prove
    // that the order was not executed.
    let error = order_refused_in_clear_text("HIRMG:{n}:2+9800::Dialog abgebrochen.+9390::Doppeleinreichung.'");
    match error {
        Error::InDoubt(doubt) => assert_eq!(doubt.security_hint(), None),
        other => panic!("expected the order in doubt, got {other:?}"),
    }
}

#[test]
fn an_unauthenticated_refusal_of_the_signature_answering_an_order_leaves_it_in_doubt() {
    // [Formals B.7.5.2] an error for the signature head rejects the whole
    // message, which from the bank would be a refusal of the credentials;
    // unsigned it proves nothing.
    let error = order_refused_in_clear_text("HIRMS:{n}:2:2+9340::Signatur fehlerhaft.'");
    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
}

#[test]
fn an_unauthenticated_ordinary_refusal_answering_an_order_leaves_it_in_doubt() {
    // [Formals B.7.6] the abort message "wird weder verschlüsselt noch
    // signiert"; under RAH-10 it can end the dialog, but not prove that the
    // order was not executed.
    let error = order_refused_in_clear_text("HIRMG:{n}:2+9800::Dialog abgebrochen.+9050::Teilweise fehlerhaft.'");
    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
}

#[test]
fn a_refusal_in_clear_text_from_a_bank_that_does_not_sign_leaves_the_order_in_doubt() {
    // [HBCI B.4] the bank's signature is optional; without it nothing on
    // protocol level vouches for a message in clear text, so it proves no
    // more about the order than an unsigned one of a signing bank.
    let error =
        order_refused_in_clear_text_by("HIRMG:{n}:2+9800::Dialog abgebrochen.+9050::Teilweise fehlerhaft.'", false);
    assert!(matches!(error, Error::InDoubt(_)), "{error:?}");
}
