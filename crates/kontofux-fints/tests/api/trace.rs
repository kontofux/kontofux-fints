//! Wire traces through whole dialogs (ARCHITECTURE §15.3): what a redacted
//! trace must never show.

use std::sync::{Arc, Mutex};

use kontofux_fints::blocking;
use kontofux_fints::op::PendingTransactions;
use kontofux_fints::trace::{TraceEvent, TraceLevel, TraceSink};
use kontofux_fints_testkit::bank::{MockBank, MockPendingItems, Scenario};
use kontofux_fints_testkit::env::{FixedClock, InsecureCountingEntropy};
use kontofux_fints_testkit::fixtures;

use crate::support::flow;

/// Keeps every rendering it is given.
#[derive(Clone, Default)]
struct Collect(Arc<Mutex<Vec<Option<String>>>>);

impl TraceSink for Collect {
    fn record(&mut self, event: &TraceEvent<'_>) {
        self.0.lock().unwrap().push(event.rendering().map(str::to_owned));
    }
}

fn traced(level: TraceLevel) -> Vec<Option<String>> {
    let items = MockPendingItems::new(fixtures::iban(fixtures::IBAN), vec![fixtures::pending_items_document()]);
    let bank = MockBank::new(Scenario::new().pending_items(items));
    let sink = Collect::default();
    let mut access = blocking::Access::builder(bank.setup(), bank.clone())
        .clock(FixedClock::default())
        .entropy(InsecureCountingEntropy::default())
        .trace(level, sink.clone())
        .build();
    flow::set_up(&mut access);
    flow::login(&mut access);
    flow::run(&mut access, PendingTransactions::of(fixtures::account())).unwrap();
    sink.0.lock().unwrap().clone()
}

/// The application's registration number goes to the bank in every dialog
/// (`HKVVB`) but is not public: a redacted trace shows a placeholder, like
/// for the PIN.
#[test]
fn a_redacted_trace_never_shows_the_product_registration() {
    let traced = traced(TraceLevel::Redacted);

    let renderings: Vec<&str> = traced.iter().map(|text| text.as_deref().unwrap()).collect();
    assert!(renderings.len() >= 4, "{renderings:?}");
    for text in &renderings {
        assert!(!text.contains(fixtures::PRODUCT), "{text}");
        assert!(!text.contains(fixtures::PIN), "{text}");
    }
    let announced = renderings.iter().filter(|text| text.contains("product: ProductId(<redacted>)")).count();
    assert!(announced >= 2, "every dialog announces the product: {renderings:?}");
}

/// The bank's list of pending transactions is personal data like the
/// statement: a redacted trace shows that the bank sent one, nothing of it.
#[test]
fn a_redacted_trace_never_shows_pending_transactions() {
    let traced = traced(TraceLevel::Redacted);

    let answer = traced.iter().flatten().find(|text| text.contains("HivmkV1")).expect("the answer is decoded");
    for content in ["TESTKIT-VMK", "Vormerkung", "35,00", "0532013000"] {
        assert!(!answer.contains(content), "{answer}");
    }
    let request = traced.iter().flatten().find(|text| text.contains("HkvmkV1")).expect("the request is decoded");
    assert!(!request.contains("0532013000"), "{request}");
}

#[test]
fn a_trace_of_the_structure_has_no_content_at_all() {
    let traced = traced(TraceLevel::Structure);

    assert!(!traced.is_empty());
    assert!(traced.iter().all(Option::is_none));
}
