# Changelog

All notable changes to the crates of this repository are documented here.
The crates are versioned and released together. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); from the first
release on, the stable tier follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html)
(`crates/kontofux-fints/docs/API.md` §2).

## Unreleased

Nothing has been released yet. The first release will contain:

### Added

- `kontofux-fints`: a sans-IO client library for FinTS 3.0 with PIN/TAN
  (including older segment versions that banks still offer): dialogs,
  synchronisation, one-step banks, strong customer authentication (TAN,
  decoupled approval, TAN media, photoTAN containers), Verification of
  Payee, accounts, balances, statements with pages (MT940 and camt),
  electronic statements, single, instant, scheduled and batch transfers,
  standing orders, direct debits, securities (holdings, transactions,
  orders), PIN and TAN-medium management; async and blocking drivers;
  persisted state with a write-ahead record of orders; redacted wire traces
  and `Debug` output that never show PINs, TANs, personal identifiers or the
  application's registration number.
  RAH-10 key media behind the unstable feature `unstable-rah`.
- `kontofux-fints-banking`: the stable application API in banking terms.
- `kontofux-fints-formats`: MT940/MT942, camt.052/053/054, pain.001,
  pain.002 and pain.008, and the securities messages MT 502, 513, 515, 535
  and 536; the SEPA character sets with the purpose conversion.
- `kontofux-fints-types`: the shared value types.
- `kontofux-fints-http`: a blocking HTTPS transport (rustls with the
  platform's verifier and trust store).
- `kontofux-fints-store-fs`: a reference file store.
- `kontofux-fints-banks`: a bank directory with the banks of the FinTS
  institute list of Die Deutsche Kreditwirtschaft (derived data, not under
  the project's licence; the crate is not published on crates.io), and a
  synthetic sample (`Directory::sample`) for examples and tests.
- `tools/kontofux-fints-banks-import`: the maintainers' tool that derives
  the directory's data from the institute list.
- `kontofux-fints-keys` (unstable tier): RAH-10 key files.
- `kontofux-fints-testkit` (unstable tier): mock bank, scripted transport,
  memory store, contracts for transports and stores.
- Fuzz targets for every reader of bank data and of stored state.

### Known limitations

- The library has not yet been used with a real bank; the behaviour of
  real banks is built in from the reports of other implementations only
  (`crates/kontofux-fints/docs/GUIDE.md`, "Bank specifics").
- RAH-10 is not ready for production use.
- The bank directory's data is as of the list it was derived from
  (`Directory::info`); banks change their addresses several times a year.
