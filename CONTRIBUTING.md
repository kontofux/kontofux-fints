# Contributing

Thank you for considering a contribution. This library handles people's
bank credentials and money, so changes are held to a high bar for
correctness and security. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md). Security problems are reported
privately ([`SECURITY.md`](SECURITY.md)), never in a public issue.

## Workflow

1. For anything bigger than a small fix, open an issue first to agree on
   the approach.
2. Read the parts of
   [`ARCHITECTURE.md`](crates/kontofux-fints/docs/ARCHITECTURE.md) your
   change touches, and [`API.md`](crates/kontofux-fints/docs/API.md) if it
   touches a public item.
3. Make the change with tests, update the documentation it affects (crate
   README, ARCHITECTURE.md, API.md, GUIDE.md) and add an entry to
   [`CHANGELOG.md`](CHANGELOG.md) under "Unreleased" if users notice it.
4. Run the [checks](#checks) and open a pull request (see
   [below](#commits-and-pull-requests)). CI must pass.

Contributions are accepted under the project's licence, GPL-3.0-or-later;
no separate agreement or sign-off is needed. By opening a pull request you
confirm that you have the right to submit the work under that licence.

## Setting up

- A Rust toolchain (the MSRV is 1.85; CI builds with the release named in
  `.github/workflows/ci.yml`) with `rustfmt` and `clippy`.
- A C compiler (and on some targets CMake): `kontofux-fints-http` uses
  rustls with the `aws-lc-rs` provider, which compiles C.
- Optional: `xmllint` (Debian: `libxml2-utils`) and the XML schemas below,
  to validate the documents the formats crate writes.
- Optional: a nightly toolchain and `cargo-fuzz` for fuzzing
  ([`fuzz/README.md`](fuzz/README.md)), `cargo-deny`, `cargo-public-api`
  and `cargo-semver-checks` for the supply-chain and API checks.

## The specifications

The protocol is implemented from the specifications only. They are
copyrighted by their publishers and are **not** part of this repository:

- FinTS 3.0 (Formals, Security PIN/TAN and HBCI, Messages, Verification of
  Payee, return codes) and FinTS 4.1 Finanzdatenformate: Die Deutsche
  Kreditwirtschaft, <https://www.fints.org/de/spezifikation>.
- DFÜ agreement, appendix 3 (data formats, MT940, camt, pain) and its XML
  schemas: <https://www.ebics.de>.
- SEPA rulebooks: European Payments Council; ISO 20022 schemas: the ISO
  20022 message archive.

Keep your copies in `spec/` at the root of the repository, which is
git-ignored; never commit them. Only the tests of `kontofux-fints-formats`
read from it: they validate against the schemas in `spec/xsd/`, under their
original file names (`camt.052.001.08.xsd`, `pain.001.001.09_GBIC_5.xsd`, …;
the list is in `crates/kontofux-fints-formats/tests/conformance/support/xsd.rs`),
and skip the validation with a message where a schema is missing.

### Local-only specification vectors

Some conformance tests also check the library against the example messages
printed in the specifications. Those examples are copyrighted like the
documents, so they are not part of the repository either: a test that reads
one prints `skipped: local-only spec vector … is absent` and passes where the
file is missing. Synthetic vectors written for this project cover the same
reading and writing code, so CI and a fresh checkout test everything without
them. With your own copy of the documents you can recreate them at these
paths and run those tests as well:

| Local file | Transcribe from |
|---|---|
| `crates/kontofux-fints/tests/vectors/pintan/F.2.2-dialog-init.request.fints` | [PINTAN F.2.2 a)], the one-step dialog initialisation |
| `crates/kontofux-fints/tests/vectors/pintan/F.2.5-dialog-end.response.fints` | [PINTAN F.2.5 b)], the bank's answer to the dialog end |
| `crates/kontofux-fints/tests/vectors/formals/B.7.6-abort.response.fints` | [Formals B.7.6], the abort message with codes 9800 and 9185 |
| `crates/kontofux-fints-formats/tests/vectors/mt502/spec_buy_market.sta`, `spec_sell_stop_limit.sta`, `spec_copy_subscription.sta` | [Datenformate C.1.2], the three examples |
| `crates/kontofux-fints-formats/tests/vectors/mt513/spec_buy.sta`, `spec_partial_fills.sta` | [Datenformate C.2], the two examples |
| `crates/kontofux-fints-formats/tests/vectors/mt515/spec_buy.sta`, `spec_bond.sta` | [Datenformate C.3], the two examples |
| `crates/kontofux-fints-formats/tests/vectors/mt535/spec_example.sta` | [Datenformate C.4], the example |
| `crates/kontofux-fints-formats/tests/vectors/mt536/spec_example.sta` | [Datenformate C.5], the example |
| `crates/kontofux-fints-formats/tests/vectors/mt940/dk_example.sta` | [DK 8.2.5], the MT940 example of the DFÜ agreement, appendix 3, version 3.8 |

[Datenformate] is FinTS 4.1 "Messages – Finanzdatenformate" of 2014-01-20;
the other short names are those of `RESEARCH.md` §1. How each example was
made concrete (the FinTS messages assembled from the segments shown, the
CR LF framing and the leading CR LF of the SWIFT messages, which lines were
joined, the synthetic accounts of the MT940 example) is documented next to
the tests that read it: `crates/kontofux-fints/tests/vectors/README.md`, the
module documentation of
`crates/kontofux-fints-formats/tests/conformance/securities/mod.rs` and
`…/conformance/mt940/example.rs`; the synthetic vectors next to them show
the exact framing. Write the files in ISO 8859-1 and never commit them: add
each path to `.git/info/exclude` so that `git status` stays clean.

Code and documents cite the specifications by short name and section, for
example `[Formals B.7.5.2]`, `[PINTAN B.4.3.3]`, `[Messages C.10.2.1]` or
`[DK 2.2.1.5]`; the short names and the exact document versions are listed
in [`RESEARCH.md`](crates/kontofux-fints/docs/RESEARCH.md) §1. Every
protocol behaviour in the code is backed by such a citation or by
documented behaviour of a bank (GUIDE.md, "Bank specifics").

## Rules

- **Never a real bank, never the network.** Tests, examples and doc tests
  use the offline stand-ins: the testkit's mock bank and scripted
  transport, hosts under `.invalid`, the synthetic sample of
  `kontofux-fints-banks` (`Directory::sample()`); the only sockets are TLS test servers on
  127.0.0.1 inside the test process (`kontofux-fints-http`). No CI job or
  tool may contact a bank. Only a maintainer tries a real bank, by hand
  (ARCHITECTURE.md §19).
- **Never real data.** Never commit PINs, TANs, logins, account numbers,
  IBANs of real accounts, product registration numbers, recorded bank
  traffic or unredacted traces. Synthetic data only: bank codes starting
  with `0`, the testkit's fixtures, well-known test IBANs.
- **Temporary directories only.** Tests and tools never read or write an
  application's real data directory; `kontofux-fints-store-fs` is always
  pointed at a temporary directory in tests and examples.
- **`unredacted-trace` is for debugging only.** It puts PINs and TANs into
  traces. Never enable it in a distributed build, a default feature or CI.
- **Clean room.** Written from the specifications: nothing is copied or
  translated from other HBCI/FinTS implementations or their bank lists
  (AqBanking, hbci4java, python-fints, phpFinTS and others), neither code
  nor text nor data. What another project reports about a bank's behaviour
  may be cited as a source, in your own words.
- **Self-contained crates.** The workspace only groups the crates. No
  `[workspace.package]`, `[workspace.dependencies]` or `[workspace.lints]`,
  no `workspace = true` keys, no build scripts, no git dependencies, no
  path dependencies outside the family (sibling path dependencies carry a
  version): each crate must build the same as a git dependency of an
  application. Each crate's `tests/independence.rs` enforces this, and
  that no crate refers to the Kontofux application (its crates, application
  id, data directories or environment variables).
- **No panics on input, no `unsafe`.** Library code denies `unwrap`,
  `expect`, `panic!`, unchecked indexing and friends (each crate's
  `Cargo.toml`); tests are exempt through `clippy.toml`. Keep the layering
  (`crates/kontofux-fints/tests/layering.rs`).
- **Secrets** live in zeroizing types and never appear in `Debug` output or
  traces.
- **Dependencies** come from crates.io only and are the ones each crate's
  `tests/independence.rs` allows; a new one needs a reason in
  ARCHITECTURE.md and must pass `cargo deny check`.
- **Style**: `rustfmt` (each crate's `rustfmt.toml`, width 120), Clippy
  warnings are errors. Don't weaken, skip or delete a test to make it pass.
  Comments say why, not what.

## Checks

CI ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) runs these;
run them before opening a pull request:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo clippy --workspace --all-targets --locked -- -D warnings
for crate in kontofux-fints-types kontofux-fints kontofux-fints-store-fs kontofux-fints-banks kontofux-fints-formats kontofux-fints-banking kontofux-fints-testkit kontofux-fints-http kontofux-fints-keys; do
    cargo clippy -p "$crate" --all-targets --no-default-features --locked -- -D warnings
done
# the stable crates as an application builds them, without the core's
# unstable features (a library build does not unify the test kit's features)
cargo clippy --lib --locked -p kontofux-fints -- -D warnings
cargo clippy --lib --locked -p kontofux-fints --no-default-features --features serde -- -D warnings
for crate in kontofux-fints-types kontofux-fints-store-fs kontofux-fints-banks kontofux-fints-formats kontofux-fints-banking kontofux-fints-http; do
    cargo clippy --lib --locked -p "$crate" --all-features -- -D warnings
done
cargo test --workspace --all-features --locked
for crate in kontofux-fints-types kontofux-fints kontofux-fints-store-fs kontofux-fints-banks kontofux-fints-formats kontofux-fints-banking kontofux-fints-testkit kontofux-fints-http kontofux-fints-keys; do
    cargo test -p "$crate" --no-default-features --locked
done
# every example, each a whole flow against the mock bank
for file in crates/kontofux-fints/examples/*.rs crates/kontofux-fints-keys/examples/*.rs; do
    crate=$(basename "$(dirname "$(dirname "$file")")")
    cargo run -p "$crate" --example "$(basename "$file" .rs)" --locked
done
for example in $(sed -n 's/^name = "\(banking-[a-z-]*\)"$/\1/p' crates/kontofux-fints-banking/Cargo.toml); do
    cargo run -p kontofux-fints-banking --all-features --example "$example" --locked
done
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked
for crate in kontofux-fints-types kontofux-fints kontofux-fints-store-fs kontofux-fints-banks kontofux-fints-formats kontofux-fints-banking kontofux-fints-testkit kontofux-fints-http kontofux-fints-keys; do
    RUSTDOCFLAGS="-D warnings" cargo doc -p "$crate" --no-deps --locked
done
# the fuzz harness, a workspace of its own
cargo fmt --manifest-path fuzz/Cargo.toml --check
cargo clippy --manifest-path fuzz/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path fuzz/Cargo.toml --lib --locked
# supply chain and licensing, if the tools are installed
cargo deny check
cargo deny --manifest-path fuzz/Cargo.toml --config deny.toml check
reuse lint
```

CI also tests each crate with the toolchain of its `rust-version`, runs
the platform-specific code on macOS and Windows, runs every fuzz target
briefly, and checks the public API (below).

## Public API

The stability tiers of [`API.md`](crates/kontofux-fints/docs/API.md) §2
decide what a change may touch:

- **Stable tier** (the default features of `kontofux-fints-types`,
  `kontofux-fints`, `-store-fs`, `-banks`, `-formats`, `-banking`, `-http`):
  every public item is documented (`missing_docs`, `# Errors` and
  `# Panics` sections are lints of these crates), entry points have a
  compiled offline example, and nothing in it names a tier-2 item
  (`crates/kontofux-fints/tests/tiers.rs`).
- **Unstable tier** (the core's features `unstable-protocol` and
  `unstable-rah`, and the crates `-keys` and `-testkit`): documented, each
  item with the "**Unstable:**" banner, and free to change in any release.
  Moving an item between the tiers is a one-line change in its module's
  declaration (`lib.rs`, `protocol_fn!`).

CI keeps the stable surface visible and checked:

- **`public-api.txt`** next to each stable crate's manifest is its public
  surface as `cargo public-api -ss` prints it (job `public-api`, pinned
  nightly). A change of the surface shows as a difference to this file:
  regenerate it with `cargo +nightly public-api -p <crate> -ss >
  crates/<crate>/public-api.txt` (or take it from the job's artifact
  `public-api`) and commit it with the change, so the review sees it. A
  crate without a committed file only gets one generated; commit it to
  start checking.
- **`cargo semver-checks`** (job `semver`) compares the stable crates with
  the newest release tag `v*` before the commit. While no release tag
  exists the job is skipped with a notice. A change it reports as breaking
  needs a breaking version (0.x: the minor) and a CHANGELOG entry, or must
  be undone.
- **MSRV** (job `msrv`): each crate is tested with the `rust-version` its
  manifest declares; raising it is a minor release, noted in the
  CHANGELOG, never beyond the rustc of Debian stable.

## Evidence beyond the mock bank

The mock bank (`kontofux-fints-testkit`) reads and writes with the
library's own codecs, so it cannot find a misreading of the specification
that both share. Two manual procedures add independent evidence; neither
runs in CI, and neither may ever touch a real bank from a test.

### Interoperability with an independent FinTS server

[`kontofux-demobank`](https://github.com/kontofux/kontofux-demobank) is a
separate project: a FinTS 3.0 PIN/TAN server in Python's standard library,
written from the specification only, sharing no code with this library.
Nothing in this repository depends on it.

1. Copy the demobank into a temporary directory (it writes its
   certificates and traces to `var/` next to itself) and start it there on
   loopback: `python3 -m demobank serve` (its README lists the users, PINs
   and scenarios: TAN, decoupled, exempt payments, payee-check outcomes,
   locked PIN, expiring dialogs).
2. In a throwaway binary **outside this repository**, build the access with
   `kontofux-fints-banking`, `kontofux-fints-http`
   (`Builder::root_certificate` with the copy's `var/tls/ca.der`,
   `without_platform_roots`, URL `https://127.0.0.1:<port>/fints/<bank>`)
   and `kontofux-fints-store-fs` in a temporary directory.
3. Run the flows (setup, login, accounts, balance, paged statements in both
   formats, every transfer kind, each payee-check outcome, a wrong and a
   locked PIN, a dropped connection after an order) and compare with the
   demobank's own trace: every rule violation it reports, and every result
   that differs from its configuration, is a finding.

### Recording a real dialog (maintainers only)

Only a maintainer contacts a real bank, by hand, with the project's own
account and product registration (ARCHITECTURE.md §19). For evidence:

- Use `TraceLevel::Redacted` (`Bank::builder(..).trace(level, sink)`) with
  a sink that writes to a file of mode 0600. It never holds the PIN or a
  TAN; segments the library does not decode are shown by their structure
  with codes in clear, and the code-like parameters of return codes (the
  methods of 3920) are shown. It is still personal data (return texts can
  name payees, amounts, IBANs): keep it like the account data and delete it
  when done.
- `TraceLevel::Full` (core feature `unredacted-trace`) holds the PIN and
  every TAN. Only on tmpfs, only for the run, and mask the user-defined
  signature of each `HNSHA` (`HNSHA:n:2+<ref>++<PIN>[:<TAN>]'`) right
  after it.
- Recorded traffic is never committed. What it shows becomes a synthetic
  vector or mock-bank scenario, written by hand with the testkit's values.

## Commits and pull requests

- One concern per pull request; no unrelated reformatting or rewrites.
- Commit subjects in the imperative, capitalised, without a trailing
  period, at most about 72 characters ("Read camt.054 notifications"); the
  body says why, wrapped at 72 columns.
- The pull request says what changed and why, which checks you ran, and
  for a change of bank-protocol behaviour the specification section or
  bank report it relies on. Fill in the template's checklist.
- Keep the history readable: squash fix-up commits before review is
  finished.
- Every commit on `main` is signed. Pull requests are squash-merged, and
  GitHub signs the resulting commit; please sign your own commits too
  ([SSH or GPG signing](https://docs.github.com/en/authentication/managing-commit-signature-verification/signing-commits)).

## Use of AI tools

AI tools are welcome, including as the main author of a change. What we
judge is the result and the evidence of care, not who typed it:

1. **You are the author.** You submit under your name and are responsible
   for correctness, licensing and follow-up fixes.
2. **Understand the change.** You can explain what it does, why it is
   designed this way, its risks and how you verified it, and you answer
   review questions in your own words, not with pasted tool output.
3. **Verify.** New behaviour has tests, the checks above pass locally, the
   pull request says what you ran, and you read the whole diff before
   opening it.
4. **Follow the project**: one concern per pull request, the design
   documents and conventions, no generated filler (comments, docs) that
   adds nothing.
5. **Disclose**: name the tools you used and for what, in one line in the
   pull request.
6. **Higher bar in critical areas** (orders and payments, the bank
   protocol, cryptography, storage): behaviour is backed by the
   specification or documented bank behaviour, never by a tool's guess;
   tests use the mock bank or fakes; the pull request states the risks.
7. **Humans only in the conversation**: no autonomous agents opening
   issues or pull requests or commenting (Dependabot excepted).

Maintainers may close pull requests that show no sign of this
verification without a detailed review. The policy applies to everyone,
maintainers included.
