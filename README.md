# kontofux-fints: FinTS/HBCI for Rust

[![CI](https://github.com/kontofux/kontofux-fints/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/kontofux/kontofux-fints/actions/workflows/ci.yml)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue.svg)](COPYING)
[![REUSE status](https://api.reuse.software/badge/github.com/kontofux/kontofux-fints)](https://api.reuse.software/info/github.com/kontofux/kontofux-fints)

A family of Rust crates for German online banking over FinTS 3.0 (formerly
HBCI) with PIN/TAN: a sans-IO protocol library, a stable application API in
banking terms, readers and writers for the documents banks exchange
(MT940, camt, pain), an HTTPS transport, a file store and a bank directory.

The library was developed for the personal finance application Kontofux
and carries the project's name, but it is meant for any application: no
crate depends on or refers to the application (every crate's
`tests/independence.rs` checks this).

## Status

**Pre-release. Nothing is released or published yet, and the library has
never talked to a real bank.** It runs end to end against the examples of
the specification and the in-process mock bank of `kontofux-fints-testkit`,
and every reader of bank data and of stored state is fuzzed. Until a first release has been checked against real banks, expect
breaking changes and bugs that only real banks reveal.

Supported banks: the library is **designed for** the German banks that
offer FinTS 3.0 with PIN/TAN, and it builds in what other implementations
report about the big banks' deviations
([`GUIDE.md`, "Bank specifics"](crates/kontofux-fints/docs/GUIDE.md#bank-specifics)).
None of this is **tested** with a real bank yet.

Using it with a real account is at your own risk. If you do: register your
application with Die Deutsche Kreditwirtschaft (every application needs
its own product registration, `setup::Product`; the library has none),
start with reading calls (accounts, balance, transactions) before any order,
keep wire traces at `TraceLevel::Redacted`, and report what you find with
the "Bank compatibility report" issue form, without credentials, account
data or unredacted traces.

What is implemented: dialogs, synchronisation, one-step banks, strong
customer authentication (TAN, decoupled approval, TAN media, photoTAN),
Verification of Payee, accounts, balances, statements with pages (MT940
and camt), pending transactions, electronic statements, single, instant,
internal (to the accounts a bank keeps as recipients),
scheduled and batch transfers, standing orders, direct debits and their
return, the user's trusted payees and exemption orders, securities
(holdings, transactions, orders), PIN and TAN-medium management. RAH-10 key files
exist in the unstable tier. The changes towards the first release are
collected in [`CHANGELOG.md`](CHANGELOG.md).

## Crates

The application API is **`kontofux-fints-banking`**: it is the crate an
application is meant to build on, and it re-exports every type the
application names. The other stable crates are building blocks; the
protocol layers behind the core's `unstable-*` features,
`kontofux-fints-keys` and `kontofux-fints-testkit` are tier 2, not covered
by semantic versioning
([`API.md` §2](crates/kontofux-fints/docs/API.md)).

| Crate | Content | Dependencies | Features | State |
|---|---|---|---|---|
| [`kontofux-fints-types`](crates/kontofux-fints-types) | the shared value types: exact `Decimal`, `Currency`, `Amount`, `Iban`, `Bic`, `BankCode`, `Date`, `Time`, `Timestamp` (re-exported by the core, the formats and the directory) | none | none | implemented |
| [`kontofux-fints`](crates/kontofux-fints) | the protocol: operations, strong customer authentication, state, async and blocking drivers, transport and store traits (stable); wire syntax, segments, security, dialog engine and RAH-10 media (tier 2, behind `unstable-*`) | `kontofux-fints-types`, `zeroize` | `getrandom` (default): OS entropy for the drivers; `serde`: `Serialize`/`Deserialize` of persisted values; `unredacted-trace`: wire traces without redaction (debugging only); `unstable-protocol`, `unstable-rah`: tier 2, not covered by semver | implemented |
| [`kontofux-fints-formats`](crates/kontofux-fints-formats) | MT940/MT942, camt.052/053/054, pain.001, pain.002, pain.008, the securities messages (MT 502, 513, 515, 535, 536); statement model, SEPA character set with the purpose conversion, schema negotiation, format detection | `kontofux-fints-types`, `quick-xml` (with `xml`) | `xml` (default): the ISO 20022 formats; `kontofux-fints`: conversions from and to `kontofux-fints`'s payload types | implemented |
| [`kontofux-fints-banking`](crates/kontofux-fints-banking) | **the stable application API**: accounts, balances, transactions (two-level, with a flat view), electronic statements, transfers prepared and submitted (immediate, instant, scheduled, batch), standing orders, direct debits, securities reading, PIN and TAN media, in banking terms, on top of `kontofux-fints` and `kontofux-fints-formats` | `kontofux-fints`, `kontofux-fints-formats` | `directory`: fill a setup from `kontofux-fints-banks` | implemented |
| [`kontofux-fints-banks`](crates/kontofux-fints-banks) | bank directory: Bankleitzahl, BIC or name to the bank's FinTS address | `kontofux-fints-types` | none | implemented; data derived from the FinTS institute list of Die Deutsche Kreditwirtschaft, not under the project's licence |
| [`kontofux-fints-store-fs`](crates/kontofux-fints-store-fs) | reference file store for the drivers: atomic, compare-and-swap, `0600` | `kontofux-fints` | none | implemented |
| [`kontofux-fints-keys`](crates/kontofux-fints-keys) | RAH-10 key files: software keys, their cryptography (RustCrypto), a passphrase-protected file format | `kontofux-fints` (with `unstable-rah`), RustCrypto crates | none | implemented; tier 2, not verified against a bank |
| [`kontofux-fints-testkit`](crates/kontofux-fints-testkit) | test support (development dependency): mock bank, scripted transport, recorder and exact replay, memory store with faults, fixed clock and entropy, the transport and store contracts | `kontofux-fints` (with `unstable-*`), `rustls` (optional) | `transport-contract`: the transport contract's TLS test server | implemented; recording files and redaction are future work |
| [`kontofux-fints-http`](crates/kontofux-fints-http) | the default HTTPS transport for the blocking driver: rustls with the platform's verifier and trust store, its own small HTTP/1.1 client, bounded and with honest delivery reporting | `kontofux-fints`, `rustls` (provider `aws-lc-rs`), `rustls-platform-verifier`, `zeroize` | none | implemented |
Only `kontofux-fints` is needed; each of the others is optional, and
`kontofux-fints-testkit` is for tests only. `kontofux-fints-http` is the one
crate with a TLS stack and needs a C compiler to build. Each crate's README
says more. The design is in
[`ARCHITECTURE.md`](crates/kontofux-fints/docs/ARCHITECTURE.md), the public
interface and its stability rules in
[`API.md`](crates/kontofux-fints/docs/API.md), a developer guide with worked
examples in [`GUIDE.md`](crates/kontofux-fints/docs/GUIDE.md), the sources
the design relies on in
[`RESEARCH.md`](crates/kontofux-fints/docs/RESEARCH.md), and the bank data's
format and origin in
[`DATA.md`](crates/kontofux-fints-banks/docs/DATA.md).

Minimum supported Rust version: 1.85 (edition 2024); 1.89 for
`kontofux-fints-store-fs` and `kontofux-fints-keys`.

## Example

Reading transactions and preparing a transfer with the application API,
blocking. These lines are part of the quick start in
[`kontofux-fints-banking`'s README](crates/kontofux-fints-banking/README.md),
which is compiled as a doc test; the crate's
[`examples/`](crates/kontofux-fints-banking/examples) run complete flows
offline against the mock bank (`cargo run -p kontofux-fints-banking
--all-features --example banking-read`).

```rust
let mut bank = Bank::builder(setup, transport).store(store).load()?;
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
let step = bank.submit(&credentials, order)?;         // payee check, TAN: `bank.resume`
bank.logout(&credentials)?;
```

## Safety properties

- **Sans-IO core.** The protocol crate owns no sockets, files, threads or
  clocks; the application supplies transport, storage, user interaction
  and its product registration.
- **No `unsafe`** in any crate, and no panics on input: library code denies
  `unwrap`, `expect`, `panic!` and unchecked indexing.
- **Secrets** (PIN, TAN, keys) live in zeroizing types and never appear in
  `Debug` output. Wire traces are redacted; the unredacted level needs the
  feature `unredacted-trace`, which is for debugging on one's own account
  only and must never be enabled in a distributed build.
- **Orders are never lost silently.** A driver with a store writes a
  record before an order leaves, so a crash or a dropped connection leaves
  an "order in doubt" the application can show, never a silent retry.
- **Bounded and fuzzed.** Every reader of bank data and of stored state has
  size limits and a fuzz target ([`fuzz/`](fuzz/README.md)).
- **TLS** is rustls with the operating system's verifier and trust store,
  and only `https` bank addresses are accepted.

The threat model is in
[`ARCHITECTURE.md` §15](crates/kontofux-fints/docs/ARCHITECTURE.md);
vulnerabilities are reported privately ([`SECURITY.md`](SECURITY.md)).

## Integrating into an application

Nothing is published on crates.io yet (every manifest says `publish =
false`); an application depends on the crates through this repository.

### Which crate for which level


| The application wants | Depend on | It gets |
|---|---|---|
| accounts, balances, typed transactions, transfers from plain fields | `kontofux-fints-banking` (it re-exports the core's types an application needs: setup, credentials, challenges, errors) | `blocking::Bank` or `client::Bank`: login, `accounts`, `balance`, `transactions` (all pages, camt or MT940, read into the two-level model), `prepare_transfer` and `submit` (the purpose conversion shown before submission; immediate, instant, scheduled), debits, standing orders, securities reading, `execute` for any core operation; challenges and Verification of Payee as values to answer with `resume` |
| full control: operations, pages, documents, its own statement handling | `kontofux-fints` (+ `kontofux-fints-formats` to read and write the documents) | `blocking::Access` or `client::Access` with `op::*`, `StatementCollector`; `op::Custom` (feature `unstable-protocol`, not covered by semver) for anything else |
| the documents only, with or without FinTS | `kontofux-fints-formats` | MT940/MT942, camt.052/053/054, pain.002 and MT 535/536 readers, the pain.001, pain.008 and MT 502 writers |
| a transport | `kontofux-fints-http` (blocking) or its own `client::Transport`/`blocking::Transport` | HTTPS with rustls and the platform's trust store |
| state in files | `kontofux-fints-store-fs`, or two functions over its own database | the driver's store with write-ahead record of orders |
| a bank's FinTS address from Bankleitzahl, BIC or name | `kontofux-fints-banks` (feature `directory` of the banking crate fills a setup from it) | lookup; the data is derived from the FinTS institute list and is not under the project's licence (`DATA.md`, "Publication") |
| tests without a bank | `kontofux-fints-testkit` as a `[dev-dependencies]` entry | the mock bank, scripted transport, memory store |

Every application supplies its own product registration with Die Deutsche
Kreditwirtschaft (`setup::Product`); the library has none.

### The dependency

All crates of the family must come from the **same** revision, or their
types won't unify: give every one of them the same `git` and `rev` (later
`tag`). Cargo finds each crate by name inside the repository's workspace.
Until the first release, pin a commit; release tags `vX.Y.Z` will never be
moved.

```toml
[dependencies]
kontofux-fints = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
kontofux-fints-formats = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
kontofux-fints-banking = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>", features = ["directory"] }
kontofux-fints-banks = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
kontofux-fints-http = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
kontofux-fints-store-fs = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }

[dev-dependencies]
kontofux-fints-testkit = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
```

**Features** (the defaults are minimal):

| Crate | Feature | Effect |
|---|---|---|
| `kontofux-fints` | `getrandom` (default) | `env::OsEntropy`, the drivers' default entropy |
| | `serde` | `Serialize`/`Deserialize` of the access state and challenges, as their canonical bytes |
| | `unredacted-trace` | wire traces without redaction: debugging on a developer's own account only |
| | `unstable-protocol` | **not covered by semver**: wire, segments, messages, the dialog engine, the security envelope, `op::Custom`, the raw parameter catalogue (`crates/kontofux-fints/docs/API.md` §2) |
| | `unstable-rah` | **not covered by semver**: RAH-10 key media (`rah`) and the drivers' key calls; needed by `kontofux-fints-keys` |
| `kontofux-fints-formats` | `xml` (default) | the ISO 20022 formats (camt, pain); without it MT940/MT942 only |
| | `kontofux-fints` | conversions from and to the core's payload types (`bridge`) |
| `kontofux-fints-banking` | `directory` | a setup's bank code and address from a `kontofux-fints-banks` entry |

`kontofux-fints-banking` enables `kontofux-fints-formats/kontofux-fints`
itself. The `unstable-*` features are tier 2 of the stability tiers
(`crates/kontofux-fints/docs/API.md` §2): an application that enables
one, or depends on `kontofux-fints-keys` or `kontofux-fints-testkit`
outside its tests, accepts breaking changes in any release. `kontofux-fints-http` is the one crate with a TLS stack (rustls with
the `aws-lc-rs` provider, which needs a C compiler; ARCHITECTURE.md §15.4).

For developing the library and an application side by side, keep the git
dependency in the manifest and override it locally in the application's
`.cargo/config.toml` (not committed):

```toml
[patch."https://github.com/kontofux/kontofux-fints"]
kontofux-fints = { path = "../kontofux-fints/crates/kontofux-fints" }
kontofux-fints-banking = { path = "../kontofux-fints/crates/kontofux-fints-banking" }
```

### Supply chain and offline builds

- **cargo-deny.** A consumer that runs `cargo deny` must allow this
  repository as a git source in its `deny.toml`:

  ```toml
  [sources]
  allow-git = ["https://github.com/kontofux/kontofux-fints"]
  ```

  The crates themselves depend only on crates.io, so they bring no further
  git source. This repository's own `deny.toml` shows the licences and the
  TLS bans the family is checked against.
- **Vendored builds (Flatpak).** Cargo records the commit of a git
  dependency in the consumer's `Cargo.lock`, and `cargo vendor` handles git
  sources. A Flatpak build that vendors with `flatpak-cargo-generator`
  (`cargo-sources.json`, generated from `Cargo.lock`) supports git sources
  only when they are pinned to a commit: depend on a `rev` or `tag`, never
  on a branch, and regenerate the sources file after every update of the
  revision. Building `kontofux-fints-http` inside the Flatpak SDK needs its
  C compiler (for `aws-lc-rs`); nothing else needs network or a build
  script of the family.
- **No network, no files of its own.** The protocol crate owns no sockets,
  files, threads or clocks; the application supplies transport, storage,
  user interaction and its product registration
  (`crates/kontofux-fints/README.md`).

## Contributing

Contributions are welcome: see [`CONTRIBUTING.md`](CONTRIBUTING.md) for the
setup, the checks CI runs and the rules (never a real bank or real data in
tests, written from the specifications only). AI-assisted contributions
are welcome under the conditions in
[`CONTRIBUTING.md`, "Use of AI tools"](CONTRIBUTING.md#use-of-ai-tools).
Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Licence

Copyright 2025-2026 The Kontofux contributors. Licensed under the GNU
General Public License, version 3 or later (`GPL-3.0-or-later`, full text
in [`COPYING`](COPYING)). An application that is distributed with these
crates must therefore be distributable under GPL-3.0-or-later as well.
Licensing of every file is declared in [`REUSE.toml`](REUSE.toml)
([REUSE](https://reuse.software/)); the code and data are written from the
public specifications, and nothing is copied from other HBCI/FinTS
implementations. The one exception to the licence is the bank directory's
data, `crates/kontofux-fints-banks/data/banks.tsv`: it is derived from the
FinTS institute list of Die Deutsche Kreditwirtschaft and not covered by
the GPL ([`LICENSES/LicenseRef-DK-FinTS-Institute-List.txt`](LICENSES/LicenseRef-DK-FinTS-Institute-List.txt),
[`DATA.md`](crates/kontofux-fints-banks/docs/DATA.md), "Publication").
