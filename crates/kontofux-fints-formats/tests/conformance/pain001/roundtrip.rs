//! No markup injection: whatever names and remittance texts
//! the writer accepts, an independent XML parser reads exactly those values
//! back from the document. Deterministic pseudo-random texts over the
//! German character set, with `&`, the one of its characters XML must
//! escape in text (`<`, `>` and `"` are outside the set and refused); and
//! the pain.001 reader reads the same values back.

use kontofux_fints_formats::pain001::{self, Account, CreditTransfer, Initiation, Remittance};
use kontofux_fints_formats::{Decimal, Limits};
use quick_xml::events::Event;

use super::{created, debtor, schema};
use crate::support::iban;

/// The characters the texts are drawn from: the German set, including the
/// ones markup is made of.
const ALPHABET: &[char] =
    &['a', 'Z', '0', ' ', '&', '\'', '/', '?', ':', '(', ')', '.', ',', '+', '-', '*', '$', '%', 'ä', 'ß', 'Ü'];

/// A text of 1 to `max` characters of the alphabet, not only blanks.
fn text(state: &mut u64, max: usize) -> String {
    let mut next = || {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        usize::try_from(*state % 1_000_003).unwrap()
    };
    let len = 1 + next() % max;
    let mut text: String = (0..len).map(|_| ALPHABET[next() % ALPHABET.len()]).collect();
    if text.trim().is_empty() {
        text.push('x');
    }
    text
}

/// The texts of every element called `name`, as a parser reads them.
fn texts(document: &[u8], name: &[u8]) -> Vec<String> {
    let mut reader = quick_xml::Reader::from_reader(document);
    let (mut inside, mut found) = (false, Vec::<String>::new());
    loop {
        match reader.read_event().unwrap() {
            Event::Start(element) => {
                inside = element.local_name().as_ref() == name;
                if inside {
                    found.push(String::new());
                }
            }
            Event::Text(content) if inside => found.last_mut().unwrap().push_str(&content.xml10_content().unwrap()),
            Event::GeneralRef(reference) if inside => {
                let entity = reference.decode().unwrap();
                let resolved = quick_xml::escape::resolve_predefined_entity(&entity).unwrap();
                found.last_mut().unwrap().push_str(resolved);
            }
            Event::End(_) => inside = false,
            Event::Eof => return found,
            _ => {}
        }
    }
}

#[test]
fn names_and_texts_come_back_from_the_document_unchanged() {
    let mut state = 0x2545_F491_4F6C_DD1D;
    let mut written = 0;
    for round in 0..300 {
        let (name, purpose) = (text(&mut state, 70), text(&mut state, 140));
        let creditor = Account::new(name.clone(), iban("DE17123456780000000001"));
        let transfer = CreditTransfer::new(creditor, Decimal::new(100, 2).unwrap())
            .with_remittance(Remittance::Unstructured(purpose.clone()));
        let initiation = Initiation::new("MSG-1", created(), debtor()).with_transfer(transfer);
        let Ok(document) = pain001::write(&initiation, schema("pain.001.001.09")) else {
            continue;
        };
        written += 1;
        let names = texts(document.xml(), b"Nm");
        assert!(names.contains(&name), "round {round}: {name:?} not in {names:?}");
        assert_eq!(texts(document.xml(), b"Ustrd"), std::slice::from_ref(&purpose), "round {round}");
        // The reader gives the same values back, without surrounding blanks.
        let read = pain001::read(document.xml(), &Limits::default()).unwrap().value;
        let transfer = &read.transfers()[0];
        assert_eq!(transfer.creditor().name(), name.trim(), "round {round}");
        assert_eq!(transfer.remittance(), &Remittance::Unstructured(purpose.trim().to_owned()), "round {round}");
    }
    assert!(written > 250, "only {written} documents were written");
}
