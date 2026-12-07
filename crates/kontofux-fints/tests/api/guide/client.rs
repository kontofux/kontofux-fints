//! ARCHITECTURE §18.1, §18.3 and §18.4, and GUIDE "Paying: with the
//! core": the async driver, run without a runtime.

use kontofux_fints::Error;
use kontofux_fints::client;
use kontofux_fints::error::Remedy;
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::{CreditTransfer, Operation};
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::OrderRef;
use kontofux_fints_testkit::bank::{MockBank, MockTanMedium, MockTanMethod, PayeeOutcome, Sca, Scenario};
use kontofux_fints_testkit::executor::block_on;
use kontofux_fints_testkit::fixtures;

use super::{AppError, NOTICE, client_access};
use crate::support::ui::Ui;

// --- ARCHITECTURE §18.1 (async) ---

async fn answer_async<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(c) => {
            let tan = ui.ask_tan(c.prompt());
            c.answer(tan)
        }
        Challenge::Decoupled(c) => {
            ui.show_approval_request(c.prompt());
            c.poll()
        }
        Challenge::Payee(c) => {
            if ui.confirm_payee(c.check()) {
                c.confirm()
            } else {
                c.cancel()
            }
        }
        other => other.cancel(),
    }
}

async fn finish<O: Operation>(
    access: &mut client::Access<MockBank>,
    ui: &Ui,
    mut challenge: Challenge<O>,
) -> Result<Reply<O::Output>, AppError> {
    let credentials = ui.credentials();
    loop {
        match access.resume(&credentials, answer_async(ui, challenge).await).await? {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(next) => challenge = next,
        }
    }
}

async fn synchronize_async(
    access: &mut client::Access<MockBank>,
    ui: &Ui,
) -> Result<kontofux_fints::op::SyncSummary, Error> {
    let credentials = ui.credentials();
    let mut step = access.synchronize(&credentials).await?;
    loop {
        match step {
            Step::Done(reply) => return Ok(reply.into_value()),
            Step::Challenge(challenge) => step = access.resume(&credentials, answer_async(ui, challenge).await).await?,
        }
    }
}

async fn choose_async(access: &mut client::Access<MockBank>, ui: &Ui) -> Result<(), AppError> {
    if access.state().selected_tan_method().is_none() {
        let id = ui.choose_tan_method(access.state().tan_methods()).ok_or("no TAN method available")?;
        access.select_tan_method(id)?;
    }
    if access.state().tan_medium_required() {
        let media = match access.list_tan_media(&ui.credentials()).await? {
            Step::Done(reply) => reply.into_value(),
            Step::Challenge(challenge) => finish(access, ui, challenge).await?.into_value(),
        };
        access.select_tan_medium(ui.choose_tan_medium(&media).ok_or("no active TAN medium")?)?;
    }
    Ok(())
}

async fn login_async(access: &mut client::Access<MockBank>, ui: &Ui) -> Result<Reply<()>, AppError> {
    let credentials = ui.credentials();
    let mut step = access.open(&credentials).await?;
    loop {
        match step {
            Step::Done(opening) => return Ok(opening),
            Step::Challenge(challenge) => step = access.resume(&credentials, answer_async(ui, challenge).await).await?,
        }
    }
}

#[test]
fn guide_first_time_setup_async() -> Result<(), AppError> {
    let ui = Ui::new();
    let scenario = Scenario::new()
        .tan_methods(vec![MockTanMethod::two_step(fixtures::tan_method(), "chipTAN").medium_required()])
        .tan_media(vec![MockTanMedium::active(fixtures::tan_medium())])
        .login_sca(Sca::Required);
    let bank = MockBank::new(scenario);
    block_on(async {
        let mut access = client_access(&bank, AccessState::new());
        let _ = access.fetch_bank_parameters().await;

        let credentials = ui.credentials();
        // The only method needs a medium: the synchronisation asks for the
        // choice first [PINTAN B.4.3.1.3].
        let summary = match synchronize_async(&mut access, &ui).await {
            Err(error) if error.remedy() == Remedy::ChooseTanMethod => {
                choose_async(&mut access, &ui).await?;
                synchronize_async(&mut access, &ui).await?
            }
            other => other?,
        };
        assert!(summary.new_system_id());
        choose_async(&mut access, &ui).await?;
        let kept = access.state().to_bytes();

        login_async(&mut access, &ui).await?;
        access.end(&credentials).await?;
        assert!(AccessState::from_bytes(&kept)?.selected_tan_medium().is_some());
        Ok(())
    })
}

// --- ARCHITECTURE §18.3 and §18.4 / GUIDE "Paying: with the core" (async) ---

/// The application's own keeping of a pending challenge (§18.3, §18.4).
#[derive(Default)]
struct PendingBytes(Option<Vec<u8>>);

impl PendingBytes {
    fn save_pending(&mut self, bytes: &[u8]) {
        self.0 = Some(bytes.to_vec());
    }
    fn load_pending(&self) -> Result<Vec<u8>, AppError> {
        self.0.clone().ok_or_else(|| "nothing pending".into())
    }
    fn clear_pending(&mut self) {
        self.0 = None;
    }
}

#[test]
fn guide_transfer_with_payee_check_and_approval_async() -> Result<(), AppError> {
    let ui = Ui::new();
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App").approve_after_polls(1);
    let outcome = PayeeOutcome::NoMatch;
    let bank = MockBank::new(Scenario::new().tan_method(method).payee_check(outcome).payee_notice(NOTICE));
    let mut store = PendingBytes::default();
    block_on(async {
        let mut access = client_access(&bank, AccessState::new());
        let credentials = ui.credentials();
        if let Step::Challenge(challenge) = access.synchronize(&credentials).await? {
            finish(&mut access, &ui, challenge).await?;
        }
        let account = access.state().user().and_then(|user| user.accounts().first()).ok_or("not set up")?.clone();
        let document = fixtures::transfer_document(1250, "E2E-1");

        let Step::Done(_opening) = access.open(&credentials).await? else {
            return Err("login challenge: handled like the challenges below".into());
        };
        let order = CreditTransfer::new(&account, document).with_reference(OrderRef::new("payment-000042")?);
        let mut step = access.execute(&credentials, order).await?;
        let receipt = loop {
            let resume = match step {
                Step::Done(reply) => break reply,
                Step::Challenge(Challenge::Payee(c)) => {
                    if ui.confirm_payee(c.check()) {
                        c.confirm()
                    } else {
                        c.cancel()
                    }
                }
                Step::Challenge(Challenge::Decoupled(c)) => {
                    store.save_pending(&c.to_bytes());
                    ui.show_approval_request(c.prompt());
                    ui.wait(c.prompt().wait());
                    c.poll()
                }
                Step::Challenge(Challenge::Tan(c)) => {
                    let tan = ui.ask_tan(c.prompt());
                    c.answer(tan)
                }
                Step::Challenge(other) => other.cancel(),
            };
            step = access.resume(&credentials, resume).await?;
        };
        store.clear_pending();
        access.end(&credentials).await?;

        assert!(receipt.value().processing_reference().is_some());
        assert!(ui.has_shown(NOTICE));
        assert_eq!(bank.ledger().executed().len(), 1);
        assert!(store.0.is_none());
        Ok(())
    })
}

#[test]
fn guide_resume_after_restart_async() -> Result<(), AppError> {
    let ui = Ui::new();
    let method = MockTanMethod::decoupled(fixtures::decoupled_method(), "App");
    let bank = MockBank::new(Scenario::new().tan_method(method));
    let mut store = PendingBytes::default();
    let mut saved_state = Vec::new();
    block_on(async {
        // The first process: the order waits for the approval when it ends.
        let mut first = client_access(&bank, AccessState::new());
        let credentials = ui.credentials();
        if let Step::Challenge(challenge) = first.synchronize(&credentials).await? {
            finish(&mut first, &ui, challenge).await?;
        }
        login_async(&mut first, &ui).await?;
        let order = CreditTransfer::new(fixtures::account(), fixtures::transfer_document(1250, "E2E-1"));
        if let Step::Challenge(challenge) = first.execute(&credentials, order).await? {
            store.save_pending(&challenge.to_bytes());
        }
        saved_state.extend(first.state().to_bytes());
        Ok::<_, AppError>(())
    })?;

    block_on(async {
        // A new process: nothing but stored bytes and the user's PIN.
        let state = AccessState::from_bytes(&saved_state)?;
        let mut access = client_access(&bank, state);
        let credentials = ui.credentials();

        match Challenge::<CreditTransfer>::from_bytes(&store.load_pending()?)? {
            Challenge::Decoupled(c) => match access.resume(&credentials, c.poll()).await {
                Ok(Step::Done(receipt)) => {
                    store.clear_pending();
                    access.end(&credentials).await?;
                    assert!(receipt.value().processing_reference().is_some());
                }
                Ok(Step::Challenge(c)) => store.save_pending(&c.to_bytes()),
                Err(Error::InDoubt(_)) => {
                    store.clear_pending();
                }
                Err(error) => return Err(error.into()),
            },
            other => return Err(format!("pending: {other:?}").into()),
        }
        assert!(store.0.is_none(), "approved at the first poll");
        assert_eq!(bank.ledger().executed().len(), 1);
        Ok(())
    })
}
