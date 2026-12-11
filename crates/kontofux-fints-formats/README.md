# kontofux-fints-formats

Readers and writers for the documents German online banking carries:
MT940/MT942 and camt.052/camt.053/camt.054 statements, pain.001 transfers, pain.008
direct debits, pain.002 status reports, and the securities messages MT 535,
MT 536, MT 502, MT 513 and MT 515.

**Status: implemented; not released.** The readers for MT940/MT942,
camt.052/camt.053/camt.054 and pain.002 and the pain.001 writer are implemented
and tested against the standards (DFÜ agreement, appendix 3; ISO 20022
schemas), as are exact value types (`Date`, `Decimal`, `Currency`, `Iban`,
`Bic`), the SEPA character sets (basic EPC and German) with `check` and
`convert` (to the basic set, every replacement reported), ISO 20022 schema names and their negotiation, and format
detection. The pain.008 writer (direct debits, CORE and B2B) is implemented
on the same infrastructure as the pain.001 writer. The securities formats
of FinTS ("Finanzdatenformate", chapter C) are implemented and tested
against that chapter: the readers of MT 535 and MT 536 (depot statement
and transactions), MT 513 and MT 515 (execution notice and settlement of
an order) and of the copy of an MT 502 (order status and history), and
the MT 502 writer (the securities order).

The crate is independent of the protocol that transports the documents: it
reads a file exported from a banking website as well as a payload received
over FinTS. The optional feature `kontofux-fints` adds the few conversions to the
payload types of the [`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints) protocol library.

| Module | Format | Direction | State |
|---|---|---|---|
| `mt940` | SWIFT MT940 and MT942, with the German structure of field 86 | read | implemented |
| `mt535`, `mt536` | SWIFT MT 535 and MT 536 (depot holdings and transactions, FinTS "Finanzdatenformate" C.4, C.5), model in `securities` | read | implemented |
| `mt502` | SWIFT MT 502 "(erweitert)", SRG 2002 (securities order for `HKWPO`, "Finanzdatenformate" C.1.2, model `securities::Order`; the copy `/COPY` of the order status and history, `securities::OrderCopy`) | write; read (copies) | implemented |
| `mt513`, `mt515` | SWIFT MT 513 and MT 515 (execution notice and settlement of an order, "Finanzdatenformate" C.2, C.3) | read | implemented |
| `camt` | ISO 20022 camt.052, camt.053 and camt.054 (versions 02 and 08) | read | implemented |
| `pain001` | ISO 20022 pain.001 (001.001.09, 001.001.03, 001.003.03), with ultimate parties; read also 001.002.03 (the documents banks list held orders with) | write, read | implemented |
| `pain002` | ISO 20022 pain.002 (001.001.10, 001.001.03), including Verification of Payee | read | implemented |
| `pain008` | ISO 20022 pain.008 (008.001.08, 008.001.02): CORE and B2B, every sequence type, amended mandates, the debtor's address outside the EU/EEA, creditor identifier with its check digits | write | implemented; shares the pain.001 infrastructure |
| `model` | `Statement`, `Balance`, `Entry` (with `Batch`), `TransactionDetails`, `Party`, `References`, `Remittance`, `TransactionCode` and the types of their less common parts (`Charge`, `ExchangeRate`, `StructuredRemittance`, `Card`, …); the flat view `Transaction` | – | types |
| `types`, `charset`, `iso20022`, `detect` | values, character set, schema names, detection | – | implemented |

The statement model has two levels, as camt has them: an `Entry` is what
the bank booked as one line (amount, dates, reversal, the bank's reference,
the `Batch` it books), and its `TransactionDetails` are the transactions it
consists of (references, counterparty, remittance). A single booking has
one, an itemised batch booking one per transaction; MT940 entries always
have one. `Statement::transactions` is the flat view.

Beyond the fields every bank fills, the model gives what the formats say
and few banks do, absent where a document does not have it: exchange rates,
charges and interest one by one, the dates of a payment, references of every
kind, structured remittance information, addresses and bank names, the card
and terminal of a card payment, the bank's words for a return, the
account's own ultimate party, the period, totals, interest conditions and
credit lines of a statement. The element for a card number is masked when
it is read, and those for what authorises a card payment are not read at
all; a bank may still write either into a free text. What has no place in the
model is not lost without a trace: unknown or contradicting parts of `:86:`
are `TransactionDetails::other_fields`, the text of an entry that cannot be
read is `Unreadable::content`. Both are personal data like the rest.

The securities messages share the SWIFT syntax of MT940 (a private module
`swift`: decoding, lexing into messages and fields, the number format `d`,
the character set and the bounds) and add the ISO 15022 structure of their
own (`mt5xx`: blocks `:16R:`/`:16S:`, fields with qualifiers, quantities,
prices, dates). Their model (`securities`) keeps what the messages say
without interpreting it: positions and sub-balances with the structured
fields `:70E:` and `:70C:`, movements per security, orders whose types make
the chapter's cross-field rules part of their shape (the prices a kind of
limit needs, the expiry date of a time limit, the peak of an iceberg),
and the trades of the confirmations with their partial fills and amounts.

Principles: readers are pure functions over bytes (suitable for fuzzing),
linear in time and free of panics; they tolerate deviations that leave
the meaning clear and report every one of them (with a `Severity`, the line
and the statement and entry), bounded by `Limits`; an item they cannot
read is never dropped silently: its statement records it
(`Statement::unreadable`, `is_complete`, and the same on the securities
statements), so that an incomplete statement cannot pass for the account;
values that must agree (batch sums, balances) are checked; writers are strict, produce
one canonical form and never replace a character on their own (the
character set is an explicit policy: the German set, with umlauts, `ß`,
`&`, `*`, `$` and `%`, by default; the basic EPC set on request); amounts are
exact decimals; names, account numbers and remittance texts never appear in
`Debug` output. `../kontofux-fints/docs/ARCHITECTURE.md` (§9.3, §16.1) has the design.

## Features

- `xml` (default): the ISO 20022 formats; brings `quick-xml`. Without it
  only the SWIFT formats (MT940/MT942 and the securities messages) remain
  and the crate depends on `kontofux-fints-types` only.
- `kontofux-fints`: the module `bridge` (payload to statements, SEPA descriptors to a
  pain.001 schema, a written document to a `SepaDocument`, a securities
  order to the `SecuritiesOrder` operation with the same depot and cash
  account, the MT 513, MT 515 and MT 502 copies of a receipt or order state
  read by their format tag).

## Development

```sh
cargo clippy -p kontofux-fints-formats --all-targets --all-features -- -D warnings
cargo clippy -p kontofux-fints-formats --all-targets --no-default-features -- -D warnings
cargo test -p kontofux-fints-formats --all-features
```

Tests: `tests/conformance/` checks every rule of the formats' standards the
crate implements, by format and chapter (DFÜ agreement, appendix 3; ISO
20022; FinTS), on the synthetic vectors in `tests/vectors/`, and on the
examples of the specifications where a developer keeps them locally
(skipped otherwise; CONTRIBUTING.md, "Local-only specification vectors");
`tests/api/` checks the public API as documented. The vectors are exact
bytes (`tests/vectors/.gitattributes`).

Written pain.001 and pain.008 documents and the ISO 20022 vectors are
validated against the official XML schemas with `xmllint`. The schemas are not in the
repository, because their licences do not clearly allow redistributing
them: put them into `spec/xsd/` at the root of the repository (git-ignored; the ISO
20022 originals, `camt.052.001.08.xsd` and so on, from the ISO 20022
message archive or the camt package of ebics.de; the German subsets
`pain.001.001.09_GBIC_5.xsd`, `pain.001.001.03_GBIC_3.xsd`,
`pain.008.001.08_GBIC_5.xsd`, `pain.008.001.02_GBIC_3.xsd`,
`pain.002.001.03_GBIC_3.xsd` and the original `pain.002.001.10.xsd` from
the schema packages of the DFÜ agreement on ebics.de). Without a schema or
without `xmllint` the validation is skipped with a message.

Minimum supported Rust version: 1.85 (edition 2024). No `unsafe`, no panics
on input. Format knowledge is written from the standards, not from other
implementations; what was verified and what is still an assumption is in
`../kontofux-fints/docs/RESEARCH.md` (R 41, R 42).

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
