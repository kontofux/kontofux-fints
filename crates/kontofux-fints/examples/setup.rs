//! First-time setup of a PIN/TAN access, asynchronous
//! (docs/ARCHITECTURE.md §18.1). Runs offline against the mock bank, which
//! demands a TAN for the login and a TAN medium for its chipTAN method.

mod support;

use kontofux_fints::client::{Access, Transport};
use kontofux_fints::error::Remedy;
use kontofux_fints::feedback::Reply;
use kontofux_fints::op::Operation;
use kontofux_fints::op::SyncSummary;
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints_testkit::bank::{MockBank, MockTanMedium, MockTanMethod, Sca, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Store, Ui};

/// Application code: turn a challenge into its answer by asking the user.
async fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(c) => {
            let tan = ui.ask_tan(c.prompt()).await;
            c.answer(tan)
        }
        Challenge::Decoupled(c) => {
            ui.wait_for_approval(c.prompt()).await;
            c.poll()
        }
        Challenge::Payee(c) => {
            if ui.confirm_payee(c.check()).await {
                c.confirm()
            } else {
                c.cancel()
            }
        }
        // A kind of challenge this application does not know yet.
        other => other.cancel(),
    }
}

/// Application code: answer challenges until a call with a dialog of its
/// own (synchronisation) is done; the access ends that dialog itself.
async fn finish<T: Transport, O: Operation>(
    access: &mut Access<T>,
    credentials: &Credentials,
    ui: &Ui,
    mut challenge: Challenge<O>,
) -> Result<Reply<O::Output>, AppError> {
    loop {
        match access.resume(credentials, answer(ui, challenge).await).await? {
            Step::Done(reply) => return Ok(reply),
            Step::Challenge(next) => challenge = next,
        }
    }
}

/// Application code: open a dialog, answering a login challenge if the bank
/// demands strong customer authentication.
async fn login<T: Transport>(
    access: &mut Access<T>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<Reply<()>, AppError> {
    let mut step = access.open(credentials).await?;
    loop {
        match step {
            Step::Done(opening) => return Ok(opening),
            Step::Challenge(challenge) => {
                step = access.resume(credentials, answer(ui, challenge).await).await?;
            }
        }
    }
}

/// Application code: the choices a dialog needs, made between dialogs. No
/// I/O but the list of the TAN media, which comes from a dialog of its own
/// and needs no system id. A bank without strong authentication over FinTS
/// (one-step, ING) needs no method.
async fn choose<T: Transport>(access: &mut Access<T>, credentials: &Credentials, ui: &Ui) -> Result<(), AppError> {
    if access.state().selected_tan_method().is_none() && !access.state().uses_one_step() {
        let id = ui.choose_tan_method(access.state().tan_methods()).ok_or("no TAN method available")?;
        access.select_tan_method(id)?;
    }
    if access.state().tan_medium_required() {
        let media = match access.list_tan_media(credentials).await? {
            Step::Done(reply) => reply.into_value(),
            Step::Challenge(challenge) => finish(access, credentials, ui, challenge).await?.into_value(),
        };
        access.select_tan_medium(ui.choose_tan_medium(&media).ok_or("no active TAN medium")?)?;
    }
    Ok(())
}

/// Application code: synchronise, answering any challenge.
async fn synchronize<T: Transport>(
    access: &mut Access<T>,
    credentials: &Credentials,
    ui: &Ui,
) -> Result<SyncSummary, kontofux_fints::Error> {
    match access.synchronize(credentials).await? {
        Step::Done(reply) => Ok(reply.into_value()),
        Step::Challenge(mut challenge) => loop {
            match access.resume(credentials, answer(ui, challenge).await).await? {
                Step::Done(reply) => return Ok(reply.into_value()),
                Step::Challenge(next) => challenge = next,
            }
        },
    }
}

async fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let transport = bank; // in a real application: the HTTPS transport, with the bank's URL
    let mut access = Access::builder(support::setup()?, transport).state(AccessState::new()).build();

    // Optional anonymous dialog for the bank parameter data. Many banks
    // refuse it, and synchronisation fetches the parameter data too.
    let _ = access.fetch_bank_parameters().await;

    let credentials = Credentials::from(ui.pin());
    // System id, parameter data and the TAN methods allowed for this user.
    // A bank may refuse the first synchronisation until the user chose (a
    // method among several, a medium the method needs): choose, then
    // synchronise again.
    let summary = match synchronize(&mut access, &credentials, ui).await {
        Err(error) if error.remedy() == Remedy::ChooseTanMethod => {
            choose(&mut access, &credentials, ui).await?;
            synchronize(&mut access, &credentials, ui).await?
        }
        other => other?,
    };
    ui.show(&format!("synchronised: {summary:?}"));
    choose(&mut access, &credentials, ui).await?;
    store.save_state(&access.state().to_bytes())?;

    // The access is set up: from now on dialogs can be opened.
    let opening = login(&mut access, &credentials, ui).await?;
    ui.show(&format!("logged in: {} return codes", opening.feedback().len()));
    access.end(&credentials).await?;
    Ok(())
}

fn main() {
    let method = MockTanMethod::two_step(fixtures::tan_method(), "chipTAN").medium_required();
    let scenario = Scenario::new()
        .tan_methods(vec![method])
        .tan_media(vec![MockTanMedium::active(fixtures::tan_medium())])
        .login_sca(Sca::Required);
    if let Err(error) = support::block_on(run(&Ui, &Store::default(), MockBank::new(scenario))) {
        println!("setup stopped: {error}");
        std::process::exit(1);
    }
}
