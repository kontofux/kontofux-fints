# kontofux-fints-testkit

Test support for the [`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints) crate family: what a
test needs to drive the library offline, deterministically and without real
data (`../kontofux-fints/docs/ARCHITECTURE.md` §17).

**Status: implemented.** The value types, the scripted transport, the
in-memory store, the deterministic clock and entropy, the recorder, the
exact replay and the mock bank work. The mock bank runs dialogs,
synchronisation, logins with and without strong customer authentication,
the TAN media dialog and every business transaction of the library
(accounts, balances, statements and pending items with pages, single,
instant, scheduled and batch transfers, transfers to the accounts it
keeps as recipients, standing orders, Verification of
Payee, SEPA direct debits CORE and B2B with the pending debits it holds, lists with pages, changes and
cancels, debits the payer returns, the user's trusted payees and exemption orders, and the securities business: depots with paged holdings and
transactions, orders it holds back for its important information until
they are confirmed, order states with copies, changes and cancellations;
the account services: electronic statements with pages and receipts that
must follow their answer, the overview, PIN change, lock and unlock with
the PIN state they leave, forced changes and dialogs of their own for the
management transactions, phones and TAN generators; and RAH-10 with key
files, with keys and cryptography the test hands in: the first key request,
submissions with or without the INI letter, signature ids against double
submission, signature-id synchronisation, key changes, locks, its own key
rollover with 9030 once the old key is retired, and spoiled answers);
each transaction
is a handler module of its own (`bank/handlers`). A file format for
recordings, replay modulo volatile fields and the redaction of recordings
are future work (ARCHITECTURE §17).

| Module | Content |
|---|---|
| `bank` | `MockBank`: an in-process bank built on the library's own codecs, described by a `Scenario` (accounts, parameter data, TAN methods including decoupled approval after n polls and their class in `HITANS`, TAN media, strong customer authentication for the login and per transaction, touchdown paging, every Verification of Payee outcome, also per payment of a batch and with the report in steps, rejections with given return codes, dialog timeout, wire faults, answer shapes of real banks with `Scenario::reshape`: return codes on other segments, another message code, data segments left out or without reference); what it saw and did is in its `Ledger` |
| `script` | `ScriptedTransport`: exact expected requests, canned answers, a `Mismatch` with the first differing byte |
| `record` | `Recorder` around any transport, exact `Replay` of a `Recording` (in memory) |
| `store` | `MemoryStore`: the store contract in memory, with injectable faults |
| `env` | `FixedClock`, `InsecureCountingEntropy` (never outside tests), `FailingEntropy` |
| `contract` | `store_contract(_async)`: the store contract for any store; `transport_contract(_async)` (feature `transport-contract`, a local TLS server with a fixed test PKI): the transport contract for any transport |
| `executor` | `block_on`: the async driver without a runtime |
| `fixtures` | synthetic bank, user, PIN, TAN, accounts and documents; `detailed_camt_document` and `detailed_mt940_document` hold what the formats may say and few banks fill |

Every transport implements both `kontofux_fints::blocking::Transport` and
`kontofux_fints::client::Transport`, and the store both store traits, so one
test body runs against both drivers.

It is a development dependency of the other crates of the family and is not
meant for production builds. It never opens a file or a socket (except the
feature `transport-contract`, which listens on 127.0.0.1 only), never talks
to a real bank and contains no real data: the bank code is `00000000`, the
accounts are the well-known test IBAN `DE89370400440532013000` and IBANs
computed for the bank code `00000000`. A recording of a real dialog contains
the PIN and the user's banking data: it lives in memory only, and only a
maintainer records a real bank, by hand.

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. **Tier 2 (unstable):** this
crate is not covered by semantic versioning and may change in any release
(`kontofux-fints` docs/API.md §2). Use it as a development dependency only.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
