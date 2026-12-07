//! A depot: its holdings across pages, and a securities order the bank
//! holds back until the user has confirmed its important information,
//! blocking (docs/GUIDE.md, "Securities"). Runs offline against the mock
//! bank, which sends the holdings in two pieces and holds the order back for
//! its risk notice.

mod support;

use kontofux_fints::blocking::{Access, Transport};
use kontofux_fints::op::{Collector, DepotStatement, Operation, SecuritiesOrder, SecuritiesOrderReceipt};
use kontofux_fints::sca::Credentials;
use kontofux_fints::sca::{Challenge, Resume, Step};
use kontofux_fints::state::AccessState;
use kontofux_fints::types::{OrderRef, SegmentId};
use kontofux_fints_testkit::bank::{MockBank, MockDepot, MockImportantInformation, Scenario};
use kontofux_fints_testkit::fixtures;
use support::{AppError, Store, Ui};

/// The most the application is willing to hold of one statement of holdings.
const MAX_HOLDINGS_BYTES: usize = 8 * 1024 * 1024;

/// An MT 502 the application wrote, for example with
/// `kontofux_fints_formats::mt502::write` (here: a stand-in).
const MT502: &[u8] = b"\r\n:16R:GENL\r\n:20C::SEME//APP-0001\r\n:23G:NEWM\r\n:16S:GENL\r\n-";

/// The holdings (MT 535) the mock bank sends, in two pieces cut inside a
/// record.
const HOLDINGS: [&[u8]; 2] = [
    b"\r\n:16R:GENL\r\n:28E:1/ONLY\r\n:20C::SEME//NONREF\r\n:23G:NEWM\r\n:98A::STAT//20261203\r\n\
:22F::STTY//CUST\r\n:97A::SAFE//00000000/9900000001\r\n:17B::ACTI//Y\r\n:16S:GENL\r\n:16R:FIN\r\n:35B:ISIN DE000TEST001\r\n",
    b"Beispiel AG\r\n:93B::AGGR//UNIT/25,\r\n:16R:SUBBAL\r\n:93C::TAVI//UNIT/AVAI/25,\r\n:16S:SUBBAL\r\n:16S:FIN\r\n-",
];

/// Application code: turn a challenge into its answer by asking the user.
fn answer<O: Operation>(ui: &Ui, challenge: Challenge<O>) -> Resume<O> {
    match challenge {
        Challenge::Tan(c) => {
            let tan = ui.ask_tan_blocking(c.prompt());
            c.answer(tan)
        }
        other => other.cancel(),
    }
}

/// Application code: run an order to its receipt, answering its challenges.
fn submit<T: Transport>(
    access: &mut Access<T>,
    credentials: &Credentials,
    ui: &Ui,
    order: SecuritiesOrder,
) -> Result<SecuritiesOrderReceipt, AppError> {
    let mut step = access.execute(credentials, order)?;
    loop {
        match step {
            Step::Done(reply) => return Ok(reply.into_value()),
            Step::Challenge(challenge) => step = access.resume(credentials, answer(ui, challenge))?,
        }
    }
}

fn run(ui: &Ui, store: &Store, bank: MockBank) -> Result<(), AppError> {
    let state = AccessState::from_bytes(&store.load_state()?)?;
    let mut access = Access::builder(support::setup()?, bank).state(state).build();
    let credentials = Credentials::from(ui.pin());
    let Step::Done(_) = access.open(&credentials)? else {
        return Err("login challenge: handled as in examples/statement.rs".into());
    };

    // A depot is an account of the user parameter data that permits the depot statement.
    let user = access.state().user().ok_or("the access is not set up")?;
    let depot = user.accounts().iter().find(|account| account.permits(SegmentId::from_static("HKWPD")));
    let depot = depot.ok_or("the user has no depot")?.reference().clone();

    // The bank may cut the MT 535 anywhere: join the fragments before reading them.
    let mut holdings = Collector::new(MAX_HOLDINGS_BYTES);
    let mut pages = access.pages(&credentials, DepotStatement::of(depot.clone()));
    let mut next = pages.next();
    while let Some(page) = next {
        next = match page? {
            Step::Done(reply) => {
                if let Some(fragment) = reply.into_value().holdings {
                    holdings.push(fragment)?;
                }
                pages.next()
            }
            Step::Challenge(challenge) => Some(pages.resume(answer(ui, challenge))),
        };
    }
    if let Some(document) = holdings.finish() {
        ui.show(&format!("MT 535 of {} bytes", document.bytes().len())); // kontofux_fints_formats::mt535::read
    }

    let order = SecuritiesOrder::new(depot.clone(), MT502.to_vec()).with_reference(OrderRef::new("depot-order-1")?);
    let receipt = submit(&mut access, &credentials, ui, order)?;
    // 3060, "Erneutes Senden erforderlich" or new important information: the bank holds the order
    // back. Show what it says; only the user confirms, by sending the order again.
    if receipt.confirmation_required() {
        if !ui.confirm_important_information(&receipt) {
            access.end(&credentials)?;
            return Err("the user did not confirm the order".into());
        }
        let seen = receipt.important_information().iter().map(|notice| notice.reference().clone());
        let confirmation = SecuritiesOrder::new(depot, MT502.to_vec()).confirming(&receipt).acknowledging(seen);
        let confirmed = submit(&mut access, &credentials, ui, confirmation)?;
        ui.show(&format!("order {:?}: {:?}", confirmed.order_id(), confirmed.status()));
    }
    access.end(&credentials)?;
    Ok(())
}

/// The bank: a depot with its holdings, and a risk notice the user must confirm before an order is executed.
fn demo_bank() -> MockBank {
    let holdings = HOLDINGS.iter().map(|piece| piece.to_vec()).collect();
    let depot = MockDepot::new(fixtures::iban(fixtures::SECOND_IBAN)).holdings(holdings);
    let notice = MockImportantInformation::new(fixtures::date(12, 1), 4, "Bitte beachten Sie die Risikohinweise.");
    MockBank::new(Scenario::new().depot(depot).important_information(notice))
}

fn main() {
    let (bank, store) = (demo_bank(), Store::default());
    // The state the first-time setup stored (examples/setup.rs).
    let stored = support::set_up_state(&bank).and_then(|state| store.save_state(&state));
    if let Err(error) = stored.and_then(|()| run(&Ui, &store, bank)) {
        println!("securities stopped: {error}");
        std::process::exit(1);
    }
}
