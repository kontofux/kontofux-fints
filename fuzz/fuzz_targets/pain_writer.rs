//! The pain.001 writer of `kontofux-fints-formats` with arbitrary names,
//! texts and amounts:
//! it never panics, and what it writes is recognised as the schema it was
//! written in.
#![no_main]

use kontofux_fints_formats::pain001::{self, Account, Created, CreditTransfer, Initiation, Remittance};
use kontofux_fints_formats::{Date, Decimal, Format, Iban, detect};
use libfuzzer_sys::fuzz_target;

/// The input as up to eight strings separated by `0xFF`, read as UTF-8
/// where possible (lossy otherwise).
fn fields(data: &[u8]) -> Vec<String> {
    data.split(|&byte| byte == 0xFF).take(8).map(|field| String::from_utf8_lossy(field).into_owned()).collect()
}

fuzz_target!(|data: &[u8]| {
    let fields = fields(data);
    let field = |index: usize| fields.get(index).cloned().unwrap_or_default();
    let cents = data.first().map_or(1, |&byte| i64::from(byte) * 997 + 1);
    let debtor = Account::new(field(0), Iban::parse("DE89370400440532013000").expect("iban"));
    let creditor = Account::new(field(1), Iban::parse("DE17123456780000000001").expect("iban"));
    let transfer = CreditTransfer::new(creditor, Decimal::new(cents, 2).unwrap())
        .with_remittance(Remittance::Unstructured(field(2)))
        .with_end_to_end_id(field(3));
    let created = Created { date: Date::new(2026, 12, 6).expect("date"), hour: 12, minute: 0, second: 0 };
    let initiation = Initiation::new(field(4), created, debtor).with_transfer(transfer);
    for schema in pain001::SUPPORTED {
        let Ok(document) = pain001::write(&initiation, schema) else { continue };
        assert_eq!(detect(document.xml()), Some(Format::Iso20022(schema)), "written in {schema}");
    }
});
