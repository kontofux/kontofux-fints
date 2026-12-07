# kontofux-fints

A Rust-native client library for the German online-banking protocols HBCI and
FinTS (FinTS 3.0 with PIN/TAN first).

**Status: implemented, not released yet**; the root README of the
repository has the details. Every business transaction of `op` runs,
offline against the specification's examples and the testkit's mock bank,
and every reader of bank data is fuzzed; the library has not yet met a
real bank.

**Independent of the Kontofux app, despite the name.** The library was first
developed inside the personal finance application Kontofux and keeps the
project's name, but it depends on nothing of that application and refers to
none of its crates, identifiers or paths (`tests/independence.rs` checks
this). It is meant for any application.

## What it is

A protocol library and nothing else. It turns typed requests into protocol
messages, protocol messages into typed results, and runs the dialog, security
and authentication state machines in between. It owns no files, sockets,
threads, clocks or user interface. The application supplies:

- **storage**: the library hands out its long-lived state and pending
  operations as bytes. Optionally the application gives a driver a store
  (two functions over its own storage); the driver then persists at the
  right moments by itself, including a write-ahead record of every order it
  is about to send, so that a crash leaves a visible "order in doubt"
  instead of nothing, and of every order the bank accepted until the
  application has taken note of it;
- **user interaction**: a demand on the user (TAN, approval on another
  device, Verification of Payee) is returned as a value and answered when and
  where the application likes, even after a restart; there are no callbacks;
- **transport**: anything that moves one message to the bank and one back,
  async or blocking;
- **its product registration** with Die Deutsche Kreditwirtschaft; the
  library has none and supplies no default.

## What a consumer has to know about FinTS

At the level most applications use (`op` with one of the drivers), the
vocabulary is banking: accounts, balances, statements, transfers. Segments,
versions, message numbers, the security envelope and bank quirks stay inside
the library. Statements and transfers are carried as documents (camt, MT940,
pain.001); reading and writing those is the job of the companion crate
`kontofux-fints-formats`, and a second one, `kontofux-fints-banking`, puts "list
accounts", "balance", "transactions as typed entries" and "transfer from
plain fields" on top of both.

Four things remain visible at every level, because only the application or
its user can supply them: the setup data (bank code, login, endpoint, product
registration), the choice of a TAN method, challenges (a TAN, an approval on
another device, a payee check), and the bytes to store (the access state and
a pending challenge). `docs/ARCHITECTURE.md` §2.1 has the full table.

## The crate family

| Crate | Content | State |
|---|---|---|
| [`kontofux-fints-types`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-types) | the shared value types (`Decimal`, `Amount`, `Iban`, `Date`, …), re-exported in `types` | implemented |
| `kontofux-fints` (this crate) | the protocol: codecs, security, dialog engine, operations, drivers | implemented |
| [`kontofux-fints-formats`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-formats) | MT940/MT942, camt.052/053/054, pain.001, pain.002, pain.008, MT 535/536/513/515, MT 502 | implemented |
| [`kontofux-fints-banking`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-banking) | the stable application API: accounts, balances, transactions, payments, securities and services in banking terms | implemented |
| [`kontofux-fints-banks`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-banks) | bank directory: Bankleitzahl, BIC or name to FinTS address | implemented; data is a synthetic sample |
| [`kontofux-fints-store-fs`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-store-fs) | reference file store for the drivers | implemented |
| [`kontofux-fints-http`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-http) | the default HTTPS transport (blocking, rustls, platform trust store) | implemented |
| [`kontofux-fints-keys`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-keys) | RAH-10 key files: software keys, their cryptography, a passphrase-protected file (tier 2) | implemented |
| [`kontofux-fints-testkit`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-testkit) | mock bank, scripted transport, memory store, the transport and store contracts (tests only) | implemented |

Only `kontofux-fints` is needed; each of the others is optional, and the
testkit is for tests only.

## Layers

Each layer uses only the layers below it (`tests/layering.rs`);
`docs/ARCHITECTURE.md` §3 has the full picture. `dialog`, `security`,
`rah` and `v3` are tier 2 (below).

| Layer | Module | Content |
|---|---|---|
| (f) drivers | `client`, `blocking` | I/O through a transport, nothing else |
| (e) operations | `op` | business transactions as typed values |
| (d) dialog | `dialog`, `sca`, `state`, `outcome`, `error` | the sans-IO engine, challenges, long-lived state, the outcome of an order |
| (c) security | `security`, `rah` | the PIN/TAN envelope; RAH-10 key media in a module of their own |
| (b) segments | `v3::segment` | typed, versioned segments and their negotiation |
| (a) wire | `v3::wire` | the delimiter syntax: lossless, tolerant, bounded |

## Stability

The public surface has three tiers (`docs/API.md` §2):

1. **Stable** (default features): the drivers `client` and `blocking`, the
   operations `op`, `sca` (challenges, `Credentials`), `state`, `outcome`,
   `error`, `feedback`, `types`, `setup`, `store`, `transport`, `limits`,
   `env`, `payload`, `compat`, `trace`. Covered by semver; every change of it
   shows in the `cargo public-api` snapshot `public-api.txt`.
2. **Unstable**, public only with a feature whose name starts with
   `unstable-` and **not covered by semver**: `unstable-protocol` (the
   modules `v3`, `dialog`, `security`, `text`, the macros `segment!` and
   `group!`, `op::Custom`, the raw parameter catalogue) and `unstable-rah`
   (the module `rah`, RAH-10 key media, and the key calls of the drivers).
   Every such item says so in its documentation. They exist for the test
   kit, the fuzz targets, `kontofux-fints-keys` and tools.
3. **Private**: everything else.

An application builds on the stable tier, or on `kontofux-fints-banking`
above it.

## What it is not

- No persistence of its own (no file or database code; a store is the
  application's, or the separate crate `kontofux-fints-store-fs`), no user interface,
  no rendering of flicker codes or images.
- No account or transaction model beyond what the protocol defines; no
  deduplication, no categorisation.
- No bank directory: the application provides the endpoint (`kontofux-fints-banks`
  can suggest one).
- No parser or writer for payload formats (MT940, camt, pain) in the core:
  documents are opaque bytes with a format tag (`kontofux-fints-formats` reads and
  writes them).
- No typed transactions and no "transfer from plain fields" in the core:
  that is a domain model and policy, the business of the thin convenience
  crate `kontofux-fints-banking` on top of `kontofux-fints` and `kontofux-fints-formats`.
- No TLS or HTTP stack in this crate: the default HTTPS transport is the
  separate crate `kontofux-fints-http`.

## Reading the documentation

- [`docs/ARCHITECTURE.md`](https://github.com/kontofux/kontofux-fints/blob/main/crates/kontofux-fints/docs/ARCHITECTURE.md): the design, its reasons,
  the roadmap and the open decisions. Start here.
- [`docs/GUIDE.md`](https://github.com/kontofux/kontofux-fints/blob/main/crates/kontofux-fints/docs/GUIDE.md): a short developer guide with worked
  examples: setup, reading, showing and answering each kind of challenge,
  paying, storage, restart, an order in doubt.
- [`docs/RESEARCH.md`](https://github.com/kontofux/kontofux-fints/blob/main/crates/kontofux-fints/docs/RESEARCH.md): the specifications and prior art
  the design relies on, with what was verified and what was not.
- `cargo doc --open`: the contract of every public item.
- [`examples/`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints/examples): first-time setup, balance and transactions with
  pagination, a transfer with strong customer authentication, resuming
  after a restart, showing each kind of challenge, an access with a store,
  securities, and electronic statements with a PIN change. Each runs its
  whole flow offline against the testkit's mock bank and prints what
  happened (`cargo run -p kontofux-fints --example <name>`).

## Using it

Through the git repository of the crate family, pinned to a commit until
the first release tag exists (versions will be tags; `docs/ARCHITECTURE.md`
§16.6 explains why crates.io comes later):

```toml
[dependencies]
kontofux-fints = { git = "https://github.com/kontofux/kontofux-fints", rev = "<commit>" }
```

Most applications want the higher-level `kontofux-fints-banking` instead.
The README at the root of the repository, "Integrating into an
application", says which crate to use at which level, the features, a local
path, `cargo deny` and vendored (Flatpak) builds.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
for file in examples/*.rs; do cargo run --example "$(basename "$file" .rs)"; done
```

The checks of the whole family are in the repository's `CONTRIBUTING.md`, "Checks".

The crate forbids `unsafe`, denies panicking constructs outside tests and has
two mandatory dependencies (`kontofux-fints-types`, `zeroize`). Tests never contact a bank and never
touch real credentials or data directories. `tests/layering.rs` enforces the
layer rule; `tests/independence.rs` keeps the crate self-contained (no workspace
inheritance, no path dependency, only the allowed dependencies, no reference
to the Kontofux application), so that it builds the same as a git dependency;
`tests/auto_traits.rs` pins the `Send` and `Sync` properties, including those
of the async driver's futures; `tests/guide.rs` checks that every code block of
the guide occurs, line after line, in a compiled example; `tests/tiers.rs`
keeps the examples and API tests on the stable tier.

Minimum supported Rust version: 1.85 (edition 2024).

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. Its default features are the
stable tier (semantic versioning from the first release on); the
`unstable-*` features are tier 2 and not covered by it ("Stability" above).

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
