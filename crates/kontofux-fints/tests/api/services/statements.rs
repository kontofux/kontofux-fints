//! Electronic statements as the application fetches them: documents with
//! their metadata, acknowledged where the bank requires it, page by page;
//! and the overview of an account's statements [Messages C.2.1.1.3,
//! C.2.1.1.4, C.2.5, C.9.4].

use kontofux_fints::blocking::DialogState;
use kontofux_fints::op::{
    AcknowledgeStatements, Balance, ElectronicStatements, Paged, PayloadFormat, ReceiptStatus, StatementOverview,
};
use kontofux_fints::sca::Step;
use kontofux_fints_testkit::bank::{MockElectronicStatement, Sca, Scenario, Transaction};
use kontofux_fints_testkit::fixtures;

use super::assert_refused;
use crate::support::flow::{done, messages, run, session, tan};
use crate::support::{Driver, Flavour};

both_drivers!(
    a_pdf_statement_comes_as_its_bytes_with_what_the_bank_says_about_it,
    the_bank_s_file_name_is_offered_as_one_harmless_path_component,
    a_pdf_the_bank_sends_base64_encoded_is_handed_out_decoded,
    pdf_falls_back_to_hkeka_where_the_bank_has_no_hkekp,
    a_bank_without_electronic_statements_is_refused_before_sending,
    only_statements_not_fetched_yet_are_delivered,
    a_statement_is_fetched_again_by_its_number,
    a_required_acknowledgement_follows_the_statement_in_the_next_message,
    a_receipt_without_a_code_is_acknowledged_without_one,
    statements_released_by_a_tan_are_acknowledged_after_the_answer_to_the_tan,
    no_acknowledgement_is_offered_where_the_bank_needs_none,
    an_acknowledgement_after_another_request_is_refused_before_sending,
    statements_across_pages_are_acknowledged_page_by_page,
    the_overview_lists_fetched_and_new_statements,
    a_bank_that_wants_receipts_gets_no_more_statements_than_one_message_acknowledges,
);

fn statement(number: u32) -> MockElectronicStatement {
    MockElectronicStatement::new(fixtures::iban(fixtures::IBAN), number, fixtures::pdf_document(number))
}

fn a_pdf_statement_comes_as_its_bytes_with_what_the_bank_says_about_it<F: Flavour>() {
    // [Messages C.2.5.2] HIEKP 2: the PDF with period, number, year, account
    // and file name. The library hands the document out as opaque bytes.
    let scenario = Scenario::new().electronic_statement(statement(11).file_name("Kontoauszug_11.pdf"));
    let (_bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    let [statement] = reply.value().as_slice() else { panic!("expected one statement, got {}", reply.value().len()) };
    assert_eq!(statement.format(), &PayloadFormat::Pdf);
    assert_eq!(statement.document().bytes(), fixtures::pdf_document(11));
    assert_eq!((statement.number(), statement.year()), (Some(11), Some(2026)));
    assert_eq!(statement.period(), Some((fixtures::date(11, 1), Some(fixtures::date(11, 30)))));
    assert_eq!(statement.iban(), Some(&fixtures::iban(fixtures::IBAN)));
    assert_eq!(statement.file_name(), Some("Kontoauszug_11.pdf"));
    assert_eq!(statement.safe_file_name().as_deref(), Some("Kontoauszug_11.pdf"));
    assert!(statement.receipt().is_none(), "the bank needs no acknowledgement");
}

fn the_bank_s_file_name_is_offered_as_one_harmless_path_component<F: Flavour>() {
    // The name is the bank's text; saved as it is, it could leave
    // the application's directory.
    let scenario = Scenario::new().electronic_statement(statement(11).file_name("../../Auszug 11/ä.pdf"));
    let (_bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    let statement = &reply.value()[0];
    assert_eq!(statement.file_name(), Some("../../Auszug 11/ä.pdf"));
    assert_eq!(statement.safe_file_name().as_deref(), Some("_.._Auszug_11__.pdf"));
}

fn a_pdf_the_bank_sends_base64_encoded_is_handed_out_decoded<F: Flavour>() {
    // [Messages C.2.5.2] "Abhängig von der Belegung des BPD-Datenelementes
    // base64 kodiert ist das PDF-Dokument nach base64 kodiert oder nicht":
    // the application gets the PDF itself either way.
    let scenario = Scenario::new().pdf_base64(true).electronic_statement(statement(11));
    let (_bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    assert_eq!(reply.value()[0].document().bytes(), fixtures::pdf_document(11));
}

fn pdf_falls_back_to_hkeka_where_the_bank_has_no_hkekp<F: Flavour>() {
    // [Messages C.2.1.1.3.5] HKEKA with Kontoauszugsformat 3
    // ("Druckaufbereitetes Dateiformat (z.B. PDF)") where the bank offers
    // no HKEKP but lists format 3 for HKEKA.
    let scenario = Scenario::new().not_offered(Transaction::ElectronicStatementPdf).electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    assert_eq!(reply.value()[0].format(), &PayloadFormat::Pdf);
    assert_eq!(reply.value()[0].document().bytes(), fixtures::pdf_document(11));
    assert_eq!(bank.ledger().submissions(Transaction::ElectronicStatement), 1);
}

fn a_bank_without_electronic_statements_is_refused_before_sending<F: Flavour>() {
    let scenario =
        Scenario::new().not_offered(Transaction::ElectronicStatementPdf).not_offered(Transaction::ElectronicStatement);
    let (bank, mut access) = session::<F>(scenario);
    let before = messages(&bank);

    let result = access.execute(&fixtures::credentials(), ElectronicStatements::pdf(fixtures::account()));

    assert_refused(result, "HKEKP", |refusal| matches!(refusal, kontofux_fints::error::NotOffered::Transaction { .. }));
    assert_eq!(messages(&bank), before, "nothing was sent");
    assert!(access.dialog_state() != DialogState::Closed);
}

fn only_statements_not_fetched_yet_are_delivered<F: Flavour>() {
    // [Messages C.2.5.2] "Bleibt das DE leer, so werden alle bislang nicht
    // abgerufenen Kontoauszüge geliefert."
    let scenario = Scenario::new().electronic_statement(statement(10).fetched()).electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    let numbers: Vec<_> = reply.value().iter().map(|statement| statement.number()).collect();
    assert_eq!(numbers, [Some(11)]);
    assert_eq!(bank.ledger().services().statements_delivered(), [11]);
}

fn a_statement_is_fetched_again_by_its_number<F: Flavour>() {
    // [Messages C.2.5.2] "kann der Kunde hier die Nummer eines bereits
    // gedruckten Auszugs angeben, um den Auszug erneut zu erhalten".
    let scenario = Scenario::new().electronic_statement(statement(10).fetched()).electronic_statement(statement(11));
    let (_bank, mut access) = session::<F>(scenario);

    let again = ElectronicStatements::pdf(fixtures::account()).number(10, Some(2026));
    let reply = run(&mut access, again).unwrap();

    assert_eq!(reply.value().len(), 1);
    assert_eq!(reply.value()[0].number(), Some(10));
    assert_eq!(reply.value()[0].document().bytes(), fixtures::pdf_document(10));
}

fn a_required_acknowledgement_follows_the_statement_in_the_next_message<F: Flavour>() {
    // [Messages C.9.4] "Die Quittung bezieht sich immer auf die unmittelbar
    // vorangegangene Kreditinstitutsantwortnachricht innerhalb eines
    // Dialoges"; the Quittungscode goes back as received.
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11).receipt_code(b"QTG-11"));
    let (bank, mut access) = session::<F>(scenario);
    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();
    let receipt = reply.value()[0].receipt().expect("the bank requires an acknowledgement");
    assert_eq!(receipt.code(), Some(b"QTG-11".as_slice()));

    let acknowledge = AcknowledgeStatements::of(reply.value()).expect("one receipt");
    run(&mut access, acknowledge).unwrap();

    assert_eq!(bank.ledger().services().acknowledged(), [Some(b"QTG-11".to_vec())]);
    let ledger = bank.ledger();
    let [.., fetched, acknowledged] = ledger.messages() else { panic!("two messages at least") };
    assert!(fetched.contains("HKEKP") && acknowledged.contains("HKQTG"));
    assert_eq!(acknowledged.dialog(), fetched.dialog());
    assert_eq!(acknowledged.number(), fetched.number() + 1);
}

fn a_receipt_without_a_code_is_acknowledged_without_one<F: Flavour>() {
    // [Messages D "Quittierung benötigt"] J: every statement is
    // acknowledged; [Messages C.9.4] Quittungscode "M: vom Kreditinstitut
    // wurde ein Quittungscode gesendet, N: sonst".
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);
    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();
    let receipt = reply.value()[0].receipt().expect("the bank requires an acknowledgement");
    assert_eq!(receipt.code(), None);

    run(&mut access, AcknowledgeStatements::of(reply.value()).expect("one receipt")).unwrap();

    assert_eq!(bank.ledger().services().acknowledged(), [None]);
}

fn statements_released_by_a_tan_are_acknowledged_after_the_answer_to_the_tan<F: Flavour>() {
    // [PINTAN B.4.2.1.1] with process 4 the statements come in the answer
    // to HKTAN process 2, not in the one to HKEKP; [Messages C.9.4] "Die
    // Quittung bezieht sich immer auf die unmittelbar vorangegangene
    // Kreditinstitutsantwortnachricht": the receipt follows that answer.
    let scenario = Scenario::new()
        .sca(Transaction::ElectronicStatementPdf, Sca::Required)
        .statement_receipts(true)
        .electronic_statement(statement(11).receipt_code(b"QTG-11"));
    let (bank, mut access) = session::<F>(scenario);
    let request = ElectronicStatements::pdf(fixtures::account());
    let challenge = tan(access.execute(&fixtures::credentials(), request));
    let reply = done(access.resume(&fixtures::credentials(), challenge.answer(fixtures::tan())));

    run(&mut access, AcknowledgeStatements::of(reply.value()).expect("one receipt")).unwrap();

    let ledger = bank.ledger();
    let [.., released, acknowledged] = ledger.messages() else { panic!("two messages at least") };
    assert!(released.contains("HKTAN") && !released.contains("HKEKP"), "{released:?}");
    assert!(acknowledged.contains("HKQTG"));
    assert_eq!(acknowledged.dialog(), released.dialog());
    assert_eq!(acknowledged.number(), released.number() + 1);
    assert_eq!(ledger.services().acknowledged(), [Some(b"QTG-11".to_vec())]);
    assert_eq!(ledger.services().refused_acknowledgements(), 0);
}

fn no_acknowledgement_is_offered_where_the_bank_needs_none<F: Flavour>() {
    // [Messages D "Quittierung benötigt"] N: no receipt, nothing to send.
    let scenario = Scenario::new().electronic_statement(statement(11));
    let (_bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    assert!(AcknowledgeStatements::of(reply.value()).is_none());
}

fn an_acknowledgement_after_another_request_is_refused_before_sending<F: Flavour>() {
    // [Messages C.9.4] the receipt refers to the answer right before it: a
    // request in between makes it refer to the wrong answer.
    let scenario = Scenario::new().statement_receipts(true).electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);
    let reply = run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();
    run(&mut access, Balance::of(fixtures::account())).ok();
    let before = messages(&bank);

    let acknowledge = AcknowledgeStatements::of(reply.value()).expect("one receipt");
    let result = access.execute(&fixtures::credentials(), acknowledge);

    assert_refused(result, "HKQTG", |refusal| matches!(refusal, kontofux_fints::error::NotOffered::NotAllowed { .. }));
    assert_eq!(messages(&bank), before);
    assert!(bank.ledger().services().acknowledged().is_empty());
}

fn statements_across_pages_are_acknowledged_page_by_page<F: Flavour>() {
    // [Formals B.6.3] the bank cuts the answer and continues from a
    // touchdown point; [Messages C.9.4] each page's statements are
    // acknowledged before the next page is asked for.
    let scenario = Scenario::new()
        .statement_receipts(true)
        .electronic_statements_per_page(1)
        .electronic_statement(statement(11))
        .electronic_statement(statement(12));
    let (bank, mut access) = session::<F>(scenario);
    let credentials = fixtures::credentials();
    let request = ElectronicStatements::pdf(fixtures::account());

    let Step::Done(first) = access.execute(&credentials, request.clone()).unwrap() else {
        panic!("no challenge expected")
    };
    let touchdown = first.touchdown().cloned().expect("a second page");
    run(&mut access, AcknowledgeStatements::of(first.value()).unwrap()).unwrap();
    let second = run(&mut access, request.continue_from(touchdown.clone())).unwrap();
    run(&mut access, AcknowledgeStatements::of(second.value()).unwrap()).unwrap();

    assert_eq!(first.value()[0].number(), Some(11));
    assert_eq!(second.value()[0].number(), Some(12));
    assert!(second.touchdown().is_none());
    assert_eq!(bank.ledger().services().acknowledged().len(), 2);
    assert_eq!(bank.ledger().services().refused_acknowledgements(), 0);
}

fn the_overview_lists_fetched_and_new_statements<F: Flavour>() {
    // [Messages C.2.1.1.4.3] one entry per statement: number, year, whether
    // it was acknowledged, whether it can be fetched.
    let scenario = Scenario::new()
        .statement_receipts(true)
        .electronic_statement(statement(10).fetched())
        .electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);

    let reply = run(&mut access, StatementOverview::of(fixtures::account())).unwrap();

    let numbers: Vec<_> = reply.value().iter().map(|summary| summary.number()).collect();
    assert_eq!(numbers, [Some(10), Some(11)]);
    assert_eq!(reply.value()[0].receipt(), ReceiptStatus::Acknowledged);
    assert!(reply.value().iter().all(|summary| summary.is_fetchable()));
    assert!(bank.ledger().services().statements_delivered().is_empty(), "the overview delivers no statement");
}

fn a_bank_that_wants_receipts_gets_no_more_statements_than_one_message_acknowledges<F: Flavour>() {
    // [Messages C.9.4] the receipts must follow the answer at once, one
    // HKQTG each: HKEKA asks for at most "Maximale Anzahl Aufträge" of
    // HIQTGS (1 at the mock) where HIEKAS allows the limit.
    let scenario = Scenario::new()
        .not_offered(Transaction::ElectronicStatementPdf)
        .statement_receipts(true)
        .electronic_statement(statement(11));
    let (bank, mut access) = session::<F>(scenario);

    run(&mut access, ElectronicStatements::pdf(fixtures::account())).unwrap();

    let hkeka = String::from_utf8_lossy(bank.ledger().sent("HKEKA")[0]).into_owned();
    assert!(hkeka.ends_with("+++1'"), "Maximale Anzahl Einträge 1: {hkeka}");
}
