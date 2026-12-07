# kontofux-fints-banks

A directory of German banks and their FinTS endpoints: given a Bankleitzahl,
a BIC or a name, which bank is it and where is its FinTS access?

**Status: API and implementation complete; the data is a synthetic
sample.** Lookup, data format, run-time replacement and overlay work and are
tested. The data embedded in this version is six banks that do not exist.
**No real bank data is in this crate yet**, and the crate is not to be
published before the terms for that data are clarified
([`docs/DATA.md`](https://github.com/kontofux/kontofux-fints/blob/main/crates/kontofux-fints-banks/docs/DATA.md)).

```rust
use kontofux_fints_banks::{BankCode, Directory};

let directory = Directory::embedded();
let bank = directory.by_bank_code(&BankCode::germany("00000001")?).ok_or("unknown bank")?;
let url = bank.pin_tan_url().ok_or("this bank has no PIN/TAN access")?;   // always https
let found = directory.search("sparkasse nirgend", 10);
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **Lookup** by Bankleitzahl, by BIC (with or without the branch code
  `XXX`) and by words of the name, town, bank code or BIC.
- **An entry** has the name, BIC, town, the address of the PIN/TAN access,
  the protocol versions and further services (key file, chip card).
- **Data embedded, replaceable at run time**: `Directory::from_bytes` reads
  a newer data file, `overlay` lays it over the embedded data, `insert`
  corrects one bank. No library release is needed for new data;
  `Directory::info` says which day the data describes and what kind it is.
- **A documented text format** (`kontofux_fints_banks::format`, `docs/DATA.md`): one
  line per bank, diffable, reproducible, read tolerantly per line and
  bounded.
- **Only `https` addresses** are ever accepted or handed out.
- **No dependencies**, no build script, no `unsafe`. Independent of the
  protocol library: the directory only helps an application fill in the
  explicit values the library takes.

A lookup result is a suggestion: bank data goes out of date, so let the
user confirm the bank and correct the address.

The real data set is produced by an import tool that is run by hand from
the two official source files; its design, the sources and the open
question of publication are in [`docs/DATA.md`](https://github.com/kontofux/kontofux-fints/blob/main/crates/kontofux-fints-banks/docs/DATA.md).

Minimum supported Rust version: 1.85 (edition 2024).

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning. The embedded data is a
synthetic sample; the code's licence does not settle the terms of real bank
data (docs/DATA.md).

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
