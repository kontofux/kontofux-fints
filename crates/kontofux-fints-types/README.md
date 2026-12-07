# kontofux-fints-types

The validated value types of the `kontofux-fints` family: `Decimal`,
`Currency`, `Amount`, `Iban`, `Bic`, `BankCode`, `Date`, `Time`,
`Timestamp`, `Weekday` and the error `InvalidValue`.

**Status: implemented and tested.** No dependencies. The protocol library
[`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints), the formats
[`kontofux-fints-formats`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-formats) and the bank directory
[`kontofux-fints-banks`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints-banks) re-export these types, so
an application compares a balance, a booked transaction and a directory
entry without conversions (`../kontofux-fints/docs/API.md` §6).

| Type | Semantics |
|---|---|
| `Decimal` | `i64` mantissa (never `i64::MIN`), scale 0 to 18; numeric `Eq`, `Ord`, `Hash` (`12.5 == 12.50`); `checked_add`/`checked_sub`, `negated`, `rescale`, `to_minor_units`; `parse` reads the ISO form only (`-12.50`, no comma, no `+`, no `.5`, no `3.`) |
| `Currency` | three upper-case ASCII letters |
| `Amount` | `Decimal` + `Currency`; `checked_add` refuses a currency mismatch; `Amount::eur("12.50")` |
| `Iban` | electronic or print form, either case; registry length per country, check digits `02`–`98`, mod 97; `Debug` shows the country only, no `Display` |
| `Bic` | 8 or 11 characters, structure checked; `institution()`, `office()` |
| `BankCode` | numeric country + national code; `BankCode::germany("12345678")` |
| `Date`, `Time`, `Timestamp` | Gregorian, years 1 to 9999; ISO `parse`/`Display`; `checked_add_days`, `days_until`, `weekday`; no clock |

There is no floating point and no unchecked constructor. The FinTS and SWIFT
comma forms of numbers are read by the crates that read those formats; this
crate offers no comma parser on purpose (`1,500`).

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
