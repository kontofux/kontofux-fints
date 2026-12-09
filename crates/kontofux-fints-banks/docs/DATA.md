# The data of `kontofux-fints-banks`

What the directory's data is, where it comes from, how it is produced and
updated, and under which terms it is in the repository.

## What ships now

- **`data/banks.tsv`**, the data of `Directory::embedded()`: the banks of
  the FinTS institute list of Die Deutsche Kreditwirtschaft (DK), derived
  from the list by the import tool described below. The file says
  `kind	official`, which `Directory::info().kind()` reports as
  `DataKind::Official`, the day the list describes (`date`) and one
  `source` line with the list's file name and SHA-256 sum. It holds only
  what the directory needs (bank code, BIC, name, town, PIN/TAN address,
  protocol versions, services); the list itself is not in the repository
  (see "Publication").
- **`data/sample.tsv`**, the data of `Directory::sample()`: six banks that do
  not exist, written by hand so that examples and tests have fixed data that
  does not change with the real list. They cannot be mistaken for real
  ones: their bank codes start with `0` (no German Bankleitzahl does),
  their BICs name the country `XX`, and their addresses are under the
  reserved top-level domain `.invalid`. The file says `kind	sample`
  (`DataKind::Sample`); a test keeps all of this true.

## The format

A data file is UTF-8 text, one record per line, fields separated by one tab.
The same format is embedded in the crate and loaded at run time.

```text
kontofux-fints-banks<TAB>1                                   first line: magic, format version
kind<TAB>official | sample | other
date<TAB>2026-11-18                                the day the data describes
source<TAB>free text                               any number; file names and checksums of the inputs
# comment
B<TAB>bank code<TAB>BIC<TAB>name<TAB>town<TAB>PIN/TAN URL<TAB>versions<TAB>services
```

| Field of a `B` line | Content |
|---|---|
| bank code | eight digits; unique in the file |
| BIC | 8 or 11 characters, or empty |
| name | 1 to 120 characters |
| town | up to 120 characters, or empty |
| PIN/TAN URL | an `https` URL, or empty. A line with another scheme is skipped |
| versions | comma-separated protocol versions as numbers: `220` for HBCI 2.2, `300` for FinTS 3.0 |
| services | comma-separated: `pintan`, `key-file`, `chip-card` |

Rules for readers: lines end with LF (CR LF is accepted); empty lines and
lines starting with `#` are ignored; fields after the eighth are ignored; a
line that cannot be used (invalid value, repeated bank code, unknown record
type) is skipped and reported, and the rest is used; unknown items of the
two lists are left out. A file without the magic, with a higher format
version or without a valid `date` is refused as a whole. Sizes are bounded
(`format::Limits`; the embedded data uses less than a tenth of each bound).

Rules for writers (`format::write`, and the import tool): the header in the
order above, then the banks sorted by bank code, lists in a fixed order, no
comments. The same directory always gives the same bytes.

Text rather than a binary format, on purpose. At a few thousand banks the
file has a few hundred kilobytes and loads in well under a millisecond per
thousand lines; nothing is gained by packing it. What is gained by text: a
data update is a diff a reviewer can read, and the output of the import is
reproducible byte for byte.

## The source

**The FinTS institute list of Die Deutsche Kreditwirtschaft**, the only
authoritative source of the FinTS addresses. DK provides it to products
registered for FinTS. It is a semicolon-separated table in Windows-1252
with CR LF line ends, one row per institute or branch: running number, bank
code, BIC, name, town, data centre, banking association, the host and IP
address of the classic HBCI access, its HBCI version, one column per
key-based security profile (DDV, RDH-1 to RDH-10, RAH-7, RAH-9, RAH-10,
each `ja` or empty), the address of the PIN/TAN access with its FinTS
version, and the date of the row's last change. A bank code can occur in
several rows (branches); the list ends with a block of empty rows. DK also
sends a history of the changes as a PDF; the tool does not read it.

Nothing else is used. In particular nothing is taken from bank lists that
other projects derived from the sources (AqBanking's `banks.data`, the
tables of other FinTS libraries): they are under licences of their own, and
a reproducible import needs the original anyway.

**Not used: the Bankleitzahlendatei of the Deutsche Bundesbank** (every
valid bank code with name, town and BIC; public, fixed-length records,
`../../kontofux-fints/docs/RESEARCH.md`, R 39). An earlier design combined
both files. The institute list now carries BIC, name and town itself, and
the directory exists to find a bank's FinTS access, which only the
institute list knows: a bank that is not in it cannot be reached through
FinTS, and the Bundesbank file would add only banks without an address.
Should a later need arise, the Bundesbank file is the one other input to
consider: for example its successor bank codes (an IBAN can still carry the
code of a bank that has merged into another), or names for codes the
institute list lacks. That would be a new, optional input of the tool with
tests of its own; it is not implemented.

## The import tool

`tools/kontofux-fints-banks-import` in the family's repository: an
ordinary binary outside the published crates, run by hand by a maintainer
when a new list arrives. It depends on `kontofux-fints-banks` for the
format. **It is not a build script**: a build never reads source data,
never touches the network and always compiles the committed
`data/banks.tsv`; anyone can build the crate without having the list.

```sh
cargo run -p kontofux-fints-banks-import -- \
    --institutes "fints_institute.csv" \
    --output crates/kontofux-fints-banks/data/banks.tsv
```

1. **The input is the file given on the command line.** The tool downloads
   nothing and reads nothing else.
2. **Encoding.** UTF-8 if the file starts with a byte order mark or is
   valid UTF-8 as a whole, otherwise Windows-1252; a byte that
   Windows-1252 does not define stops the tool.
3. **Layout.** Fields in double quotes may contain separators and line
   breaks. The header must be exactly the one layout the tool knows (runs
   of blanks inside a header cell count as one blank): a renamed, moved,
   added or missing column stops the tool, naming the column, rather than
   being read by position. A new layout is a change of the tool.
4. **Rows.** A row without any value besides its running number is skipped
   and counted. Every other row must have as many fields as the header and
   values the tool understands; otherwise the tool stops, naming the line
   and the column. Names and towns are taken with line breaks and runs of
   blanks made one blank.
5. **Bank codes with several rows** must agree on the PIN/TAN address, or
   the tool stops and names every such bank code with the lines and
   addresses: a silent choice between two addresses is not acceptable for
   a value that decides where a PIN is sent. A row without an address
   takes no part in this comparison. The bank's name is the one most of
   its rows give (on a tie, the first row's); town and BIC are those of the
   first row with that name; versions and services are those of all rows
   together. Codes whose rows differ in name, town, BIC or services are
   reported.
6. **Values left out, reported:** a PIN/TAN address that is not a plain
   `https` URL (the bank is written without one, and without `pintan`); a
   BIC that is no valid BIC (the list has placeholders such as `#NV`; the
   bank is written without one).
7. **Date.** The newest "Datum letzte Änderung" of the list, the day the
   list describes; `--date YYYY-MM-DD` sets a later day, an earlier one is
   refused. A list without any change date needs `--date`.
8. **Write** with `kontofux_fints_banks::format::write`: sorted, canonical,
   `kind	official`, the date, and one `source` line with the input's file
   name and SHA-256 sum. The output is written to a temporary file and
   renamed over the old one, so a failed run leaves it untouched.
9. **Check**: the output is read back with the crate's own reader and must
   load without a skipped line, with every bank, and write back to the same
   bytes.

The tool prints a report: rows read, empty rows skipped, banks written,
bank codes with several rows, the differences of step 5 and the values of
step 6.

### From the columns of the list to the format

| Column of the list | Field of the format |
|---|---|
| `BLZ` | bank code |
| `BIC` | BIC (left out if invalid) |
| `Institut` | name (step 5) |
| `Ort` | town (step 5) |
| `PIN/TAN-Zugang URL` | PIN/TAN URL; a valid `https` address adds `pintan` to the services |
| `HBCI-Version` (`2.2`, `3.0`) | versions (`220`, `300`) |
| `Version` (`FinTS V3.0`) | versions (`300`) |
| `DDV` = `ja` | services: `chip-card` |
| any of `RDH-1` … `RDH-10`, `RAH-7`, `RAH-9`, `RAH-10` = `ja` | services: `key-file` |
| `Datum letzte Änderung` (`DD.MM.YYYY`) | `date`: the newest of all rows (step 7) |
| `Nr.` | only in messages |
| `RZ`, `Organisation`, `HBCI-Zugang DNS`, `HBCI- Zugang IP-Adresse` | not used: the format has no field for them |

A version is written `major.minor` (or `major.minor.patch`), one digit
each; a flag is `ja` or empty. Any other value stops the tool, naming the
line and column, rather than being guessed. The versions of a bank are
those of both accesses together: the format has one list. The list does
not say whether an RDH or RAH profile is used with a key file or a chip
card; `key-file` stands for both, `chip-card` only for DDV.

The tool's tests use synthetic lists in this layout (made-up banks with
codes starting with `0` and hosts under `.invalid`), never the real list.

Reproducible: the same list and the same date give the same bytes, so a
reviewer who has the list can verify a data update, and the `source` line
says which list it was.

## Updating without a release

Bank data changes more often than a library should be released. An
application can therefore carry its own data file and load it at run time:

```rust
use kontofux_fints_banks::Directory;

fn directory(newer: Option<&[u8]>) -> Directory {
    let mut directory = Directory::embedded();
    // A file the application obtained through its own update channel.
    if let Some(Ok(loaded)) = newer.map(Directory::from_bytes) {
        // After an upgrade of the library the embedded data can be the
        // newer one: a kept file that is older must not win over it.
        if loaded.directory.info().date() >= directory.info().date() {
            directory.overlay(loaded.directory);
        }
    }
    directory
}
```

`overlay` does what it is told: the banks of the directory laid over always
replace those underneath, whatever the two dates say. Which data is newer is
for the caller to check, as above, because only the caller knows whether a
file is an update or a deliberate correction.

A data file decides where a user's PIN is sent. Load one only from where
the application itself comes from, over the same trusted channel.

## Publication

The repository includes the data derived from the institute list,
`data/banks.tsv`, and nothing else of it:

- **The originals are not in the repository**: neither the list (as CSV or
  spreadsheet) nor DK's history of changes. A maintainer keeps them
  locally, outside version control.
- **Terms.** The data is DK's. DK provides the list to registered FinTS
  products; the project includes it in the derived form above, and holds
  no licence grant for it. It is therefore not covered by the project's
  licence: `REUSE.toml` marks `data/banks.tsv` with DK as the holder and
  `LicenseRef-DK-FinTS-Institute-List`, whose text in `LICENSES/` states
  this provenance.
- **Not published on crates.io** (`publish = false`); the crate is
  distributed with the repository. No other crate of the family depends on
  it by default (`kontofux-fints-banking` only with its feature
  `directory`).

**Updating the data** when DK sends a new list:

1. Keep the new list locally, outside the repository (or in its root under
   a name listed in `.git/info/exclude`); never commit it.
2. Run the tool as above. If it stops, read why: a new layout needs a
   change of the tool and its tests; conflicting addresses need a question
   to DK or a correction that is documented, never a silent choice.
3. Read the report and the diff of `data/banks.tsv`: banks added, removed,
   moved to another address. Check doubtful changes against DK's history of
   changes.
4. Commit `data/banks.tsv` alone, with the report's numbers in the commit
   message. The tests check that the data loads completely, is
   `official`, has only `https` addresses and fits the limits.
