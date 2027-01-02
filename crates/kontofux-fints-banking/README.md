# kontofux-fints-banking

Online banking in banking terms, on top of the `kontofux-fints` protocol
library and the `kontofux-fints-formats` document formats: the stable
application API of the family. An application needs this crate, a
transport (`kontofux-fints-http`, or its own) and optionally a store
(`kontofux-fints-store-fs`); every type it names is defined or re-exported
here.

**Status:** tested offline against the mock bank of
`kontofux-fints-testkit`, with both facades; not yet tried against a real
bank.

## Quick start

```rust,no_run
use kontofux_fints_banking::blocking::{Bank, Store, Transport};
use kontofux_fints_banking::{Amount, Credentials, Iban, Period, Setup, Speed, Step, Transfer};
# fn quick_start(setup: Setup, transport: impl Transport, store: impl Store, credentials: Credentials) -> Result<(), Box<dyn std::error::Error>> {

// `transport`: `HttpsTransport::new(&url)?` (kontofux-fints-http);
// `store`: `FileStore::open(app_data_dir)?` (kontofux-fints-store-fs).
let mut bank = Bank::builder(setup, transport).store(store).load()?;
if bank.tan_method_required() {
    bank.synchronize(&credentials)?;                  // once; may return a challenge
    let method = bank.tan_methods()[0].id();          // the user's choice
    bank.select_tan_method(method)?;
}
bank.login(&credentials)?;                            // a challenge goes to `bank.resume`
let account = bank.known_accounts()[0].clone();
if let Step::Done(reply) = bank.transactions(&credentials, &account, Period::all())? {
    for transaction in reply.value().booked() {
        println!("{:?} {:?}", transaction.amount(), transaction.counterparty());
    }
}
let transfer = Transfer::new("Jürgen Müller", Iban::parse("DE02 1203 0000 0000 2020 51")?, Amount::eur("12.50")?)
    .purpose("Rechnung 42 – Café");
let order = bank.prepare_transfer(&account, &transfer, Speed::Standard)?;  // no I/O, every check
for conversion in order.conversions() {
    println!("{} is sent as {}", conversion.original(), conversion.sent());
}
let step = bank.submit(&credentials, order)?;         // payee check, TAN: `bank.resume`
bank.logout(&credentials)?;
# let _ = step;
# Ok(())
# }
```

The examples in `examples/` run complete flows against the mock bank and
print what happens: `banking-setup` (feature `directory`), `banking-read`,
`banking-transfer` (async), `banking-scheduled`, `banking-internal`,
`banking-returned`, `banking-trusted`, `banking-exemption`,
`banking-services`. The developer guide is `../kontofux-fints/docs/GUIDE.md`.

## What it takes off the application

- **The dialog.** The bank access owns its one dialog: `login`, calls,
  `logout`. A call that needs the user returns a challenge (the protocol
  library's `Challenge`, re-exported), and `resume` continues whatever
  returned it; meanwhile every other call is refused with `Error::Busy`
  before anything is sent. Calls that need no login (`synchronize`,
  `tan_media`, `change_pin` and `lock_pin` when logged out, and
  `unlock_pin`, which is refused while logged in) run in a dialog of their
  own.
- **Reading.** Accounts, balances, transactions (in the format the bank
  offers, across pages and challenges, joined and read into typed entries;
  `booked()` holds booked entries only), the pending transactions some
  banks name only in a list of their own (`transactions_with_pending`,
  which says whether they are all), electronic statements, depots,
  orders the bank holds. A result that is not all the bank holds is
  `Error::Incomplete`, with what was read inside.
- **Orders in two steps.** `prepare_*` checks everything that needs no I/O
  and writes the payment document in a schema the bank accepts; the
  prepared order shows what will be sent, including every character the
  purpose conversion replaced. `submit` sends exactly that. Transfers
  (standard, instant, scheduled, batch), transfers to the accounts the
  bank keeps as recipients (often without a TAN), standing orders, direct debits
  (single and batch, CORE and B2B), the return of a debit as its payer, the user's trusted payees, the exemption orders for investment income, and the changes and deletions of what
  the bank lists or the application knows by its order id. A prepared
  order can be kept as bytes and submitted later or from another process
  (`to_bytes`, `from_bytes`), exactly as it was shown.
- **Interruptible.** A `CancelToken` stops a call from another thread;
  an order that may have left is reported in doubt, never as not sent.
- **Nothing is lost.** Electronic statements are handed over before they
  are acknowledged; accepted orders stay in the record until the
  application acknowledges them, orders in doubt until it resolves them.
- **Everything else** of the protocol library runs in the facade's dialog
  with `execute` and `resume_execute`.

## Characters

Payment documents allow the DK set: the basic SEPA set plus
`ä ö ü Ä Ö Ü ß & * $ %`. Names are sent as written (Verification of Payee
compares them); a name outside the DK set is an error naming the party.
The purpose is converted to the basic SEPA set by default (`ü` to `ue`,
`é` to `e`, `&` to `+`), and the conversion is part of the prepared order;
a character without a sensible replacement is an error naming it.
`Transfer::keep_purpose` opts out.

## Async and blocking

`client::Bank` (async, no particular runtime) and `blocking::Bank` are
twins: both run the same sans-IO plans, and a test checks that their
methods match. The full documentation is on `blocking::Bank`.

Minimum supported Rust version: 1.85 (edition 2024). No `unsafe`.

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
