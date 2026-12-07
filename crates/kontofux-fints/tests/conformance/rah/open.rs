//! [HBCI B.5, C.1.3.2.6 steps A5 to M9] Opening the bank's RAH-10
//! messages: decrypting the session key with the user's encryption key the
//! encryption head names, decrypting, verifying the bank's signature with
//! its trusted signing key. Every failure is a typed error and leaves the
//! state untouched: nothing of a message that does not open is applied.

use kontofux_fints::dialog::{Authenticated, Dialog, Open, Progress, Transmit};
use kontofux_fints::error::Error;
use kontofux_fints::error::SecurityError;
use kontofux_fints::sca::Credentials;
use kontofux_fints::state::AccessState;

use super::{Answer, BankSignature, bank_answer, bank_hnvsk, crypto};
use crate::dialogs::synchronised;
use crate::support::fixture::{SequenceEntropy, env, setup};
use crate::support::rah::{self, BANK_SIGNING, USER_SIGNING};

const SESSION_KEY: [u8; 32] = [0x5A; 32];

/// The data of a successful initialisation answer [Formals C.3.2].
const CONTENT: [&str; 2] =
    ["HIRMG:{n}:2+0010::Nachricht entgegengenommen.'", "HIRMS:{n}:2:3+0020::Dialoginitialisierung erfolgreich.'"];

/// A login under RAH-10 with a medium whose bank signs (`signs`), and the
/// state of a synchronised access.
fn login(signs: bool) -> (Transmit<Open<Authenticated>>, Credentials, AccessState) {
    let state = synchronised(912);
    let (_, credentials) = rah::credentials(crypto(), Some(signs));
    let mut entropy = SequenceEntropy::new();
    let transmit =
        Dialog::<Authenticated>::open(&setup(), &state, &credentials, &mut env(&mut entropy)).expect("built");
    (transmit, credentials, state)
}

/// Receives `answer` and checks that a failure left the state as it was.
fn receive(answer: &[u8], signs: bool) -> Result<Progress<Open<Authenticated>>, Error> {
    let (transmit, credentials, mut state) = login(signs);
    let revision = state.revision();
    let mut entropy = SequenceEntropy::new();
    let received = transmit.receive(answer, &credentials, &mut state, &mut env(&mut entropy));
    if received.is_err() {
        assert_eq!(state.revision(), revision, "a refused message changed the state");
    }
    received
}

fn refused(result: Result<Progress<Open<Authenticated>>, Error>) -> SecurityError {
    match result {
        Err(Error::Security(error)) => error,
        other => panic!("expected a security error, got {other:?}"),
    }
}

#[test]
fn an_answer_signed_with_the_trusted_key_opens() {
    let answer = bank_answer(&CONTENT, BankSignature::By(BANK_SIGNING), bank_hnvsk(1, &SESSION_KEY));
    match receive(&answer, true) {
        Ok(Progress::Done(opened)) => {
            let codes: Vec<u16> = opened.reply.feedback().iter().map(|feedback| feedback.code().get()).collect();
            assert!(codes.contains(&10), "{codes:?}");
        }
        other => panic!("expected an open dialog, got {other:?}"),
    }
}

#[test]
fn an_unsigned_answer_is_refused_while_the_bank_signs() {
    // [HBCI B.4] the bank's signature is optional for a bank, but a bank
    // with a signing key signs "grundsätzlich" [B.6.2.2]: an unsigned
    // answer is not the bank's.
    let answer = bank_answer(&CONTENT, BankSignature::None, bank_hnvsk(1, &SESSION_KEY));
    assert_eq!(refused(receive(&answer, true)), SecurityError::Unsigned);
}

#[test]
fn an_answer_signed_with_another_key_is_refused() {
    let answer = bank_answer(&CONTENT, BankSignature::By(USER_SIGNING), bank_hnvsk(1, &SESSION_KEY));
    assert_eq!(refused(receive(&answer, true)), SecurityError::BadSignature);
}

#[test]
fn a_changed_content_is_refused() {
    let answer = bank_answer(&CONTENT, BankSignature::By(BANK_SIGNING), bank_hnvsk(1, &SESSION_KEY));
    let answer = replace(&answer, b"Nachricht entgegengenommen", b"Nachricht entgegengenommeN");
    assert_eq!(refused(receive(&answer, true)), SecurityError::BadSignature);
}

#[test]
fn head_and_tail_must_carry_the_same_control_reference() {
    // [HBCI D "Sicherheitskontrollreferenz"] "muss mit der entsprechenden
    // Information im Signaturabschluss übereinstimmen".
    let answer = bank_answer(&CONTENT, BankSignature::By(BANK_SIGNING), bank_hnvsk(1, &SESSION_KEY));
    let answer = replace(&answer, b"HNSHA:5:2+4711", b"HNSHA:5:2+4712");
    assert_eq!(refused(receive(&answer, true)), SecurityError::BadSignature);
}

#[test]
fn an_answer_for_a_key_the_medium_does_not_hold_is_refused() {
    // [HBCI B.5.3] the encryption head names the receiver's key.
    let answer = bank_answer(&CONTENT, BankSignature::By(BANK_SIGNING), bank_hnvsk(7, &SESSION_KEY));
    assert_eq!(refused(receive(&answer, true)), SecurityError::UnknownKey);
}

#[test]
fn a_session_key_that_does_not_decrypt_is_refused_without_detail() {
    // [HBCI B.2.2] "außer dem negativen Prüfergebnis selbst keine weiteren
    // Details": a broken padding is the same error as any other.
    let mut hnvsk = bank_hnvsk(1, &SESSION_KEY);
    let mut key = hnvsk.encryption.key.as_bytes().to_vec();
    key[0] = 0x01;
    hnvsk.encryption.key = kontofux_fints::v3::segment::element::Bin::new(key).unwrap();
    let answer = bank_answer(&CONTENT, BankSignature::By(BANK_SIGNING), hnvsk);
    assert_eq!(refused(receive(&answer, true)), SecurityError::Undecryptable);
}

#[test]
fn a_bank_without_signing_key_answers_unsigned() {
    // [HBCI B.4] "Die Signatur von Kreditinstitutsnachrichten ist
    // optional"; [B.3.1.1.2 case B] the bank has an encryption key only.
    let answer = bank_answer(&CONTENT, BankSignature::None, bank_hnvsk(1, &SESSION_KEY));
    assert!(matches!(receive(&answer, false), Ok(Progress::Done(_))));
}

#[test]
fn a_pin_tan_envelope_is_not_opened_with_a_key() {
    // [Formals C.1.3] "Kunde und Kreditinstitut haben stets dasselbe
    // Verschlüsselungsverfahren anzuwenden".
    let answer = vector!("dialogs/login_exempt/01-init.response.fints");
    assert_eq!(refused(receive(answer, true)), SecurityError::InvalidEnvelope);
}

/// The answer `content` in clear text, without `HNVSK` and `HNVSD`.
fn clear_text(content: &[&str], signature: BankSignature) -> Vec<u8> {
    let content = content.iter().map(|segment| segment.as_bytes().to_vec()).collect();
    Answer { dialog: "DIALOG0002", number: 1, content, signature, encryption: None }.build()
}

/// The codes of a refusal that is the bank's, not a security error.
fn bank_codes(result: Result<Progress<Open<Authenticated>>, Error>) -> Vec<u16> {
    match result {
        Err(Error::Security(error)) => panic!("expected the bank's refusal, got {error:?}"),
        Err(error) => {
            error.feedback().expect("the bank's codes").iter().map(|feedback| feedback.code().get()).collect()
        }
        Ok(progress) => panic!("expected the bank's refusal, got {progress:?}"),
    }
}

#[test]
fn an_answer_in_clear_text_is_refused_even_if_signed() {
    // [Formals C.1.3] "Grundsätzlich sind … alle Kreditinstitutsnachrichten
    // eines Dialoges zu verschlüsseln … Unverschlüsselte Nachrichten, die
    // keiner der oben genannten Ausnahmen zuzuordnen sind, sind vom
    // empfangenden System abzulehnen": a successful initialisation answer is
    // none of them, whether signed or not.
    for signature in [BankSignature::By(BANK_SIGNING), BankSignature::None] {
        let answer = clear_text(&CONTENT, signature);
        assert_eq!(refused(receive(&answer, true)), SecurityError::InvalidEnvelope, "{signature:?}");
    }
}

#[test]
fn the_abort_message_in_clear_text_is_the_banks_refusal() {
    // [Formals B.7.6] the abort message (HNHBK, HIRMG, HNHBS) "wird weder
    // verschlüsselt noch signiert"; "Das Kundenprodukt sollte in jedem Fall
    // die Abbruchnachricht … entgegennehmen und dem Kunden anzeigen". It
    // carries failure codes only, so taking it unauthenticated applies
    // nothing.
    let codes = bank_codes(receive(vector!("messages/abort.response.fints"), true));
    assert!(codes.contains(&9800), "{codes:?}");
}

#[test]
fn a_signed_answer_in_clear_text_with_failure_codes_only_is_the_banks_refusal() {
    // [HBCI B.3.2 "Überschreiten der Anzahl der Falschsignaturen"] "Die
    // Antwort ist beim RAH-Verfahren signiert … aber nicht verschlüsselt. In
    // der Antwortnachricht teilt das Kreditinstitut lediglich den Grund des
    // Dialogendes mit"; [Codes] 9360 "Schlüssel wurde gesperrt".
    let answer = clear_text(
        &["HIRMG:{n}:2+9800::Dialog abgebrochen.+9340::Signatur fehlerhaft.+9360::Schluessel wurde gesperrt.'"],
        BankSignature::By(BANK_SIGNING),
    );
    let codes = bank_codes(receive(&answer, true));
    assert!(codes.contains(&9360), "{codes:?}");
}

fn replace(message: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let at = message.windows(from.len()).position(|window| window == from).expect("present");
    let mut changed = message.to_vec();
    changed[at..at + to.len()].copy_from_slice(to);
    changed
}
