# The data of `kontofux-fints-banks`

What the directory's data is, where the real data will come from, how it is
produced, and why none of it is in the repository yet.

## What ships now

`data/banks.tsv` is a **synthetic sample**: six banks that do not exist,
written by hand so that the API, the tests and the examples work. They
cannot be mistaken for real ones: their bank codes start with `0` (no German
Bankleitzahl does), their BICs name the country `XX`, and their addresses
are under the reserved top-level domain `.invalid`. The file says
`kind	sample`, which `Directory::info().kind()` reports as
`DataKind::Sample`; a test keeps all of this true.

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
| versions | comma-separated numbers of the "HBCI-Version" field: `220`, `300`, `410` |
| services | comma-separated: `pintan`, `key-file`, `chip-card` |

Rules for readers: lines end with LF (CR LF is accepted); empty lines and
lines starting with `#` are ignored; fields after the eighth are ignored; a
line that cannot be used (invalid value, repeated bank code, unknown record
type) is skipped and reported, and the rest is used; unknown items of the
two lists are left out. A file without the magic, with a higher format
version or without a valid `date` is refused as a whole. Sizes are bounded
(`format::Limits`).

Rules for writers (`format::write`, and the import tool): the header in the
order above, then the banks sorted by bank code, lists in a fixed order, no
comments. The same directory always gives the same bytes.

Text rather than a binary format, on purpose. At a few thousand banks the
file has a few hundred kilobytes and loads in well under a millisecond per
thousand lines; nothing is gained by packing it. What is gained by text: a
data update is a diff a reviewer can read, and the output of the import is
reproducible byte for byte.

## The sources of the real data

Two official files, combined by bank code:

1. **The institute list of Die Deutsche Kreditwirtschaft** ("FinTS
   Institute"): per institute the bank code, BIC, name, town, the address
   of the PIN/TAN access with its FinTS version, the host of the classic
   HBCI access with its version, and which key-based security methods the
   bank supports. This is the only authoritative source of the FinTS
   addresses. It is distributed to registered products only; its exact
   columns and encoding are to be taken from the list itself
   (`../../kontofux-fints/docs/RESEARCH.md`, R 23 and R 40).
2. **The Bankleitzahlendatei of the Deutsche Bundesbank**: every valid bank
   code with name, postal code, town, short name and BIC. Public, published
   four times a year, fixed-length records of 168 characters (174 in the
   extended version); the record layout is verified in
   `../../kontofux-fints/docs/RESEARCH.md`, R 39.

Nothing else is used. In particular nothing is taken from bank lists that
other projects derived from these sources (AqBanking's `banks.data`, the
tables of other FinTS libraries): they are under licences of their own, and
a reproducible import needs the originals anyway.

## The import tool (designed, not written)

An ordinary binary in the repository, `kontofux-fints-banks-import`, run by hand by
the maintainer when a source file changed. **It is not a build script.** A
build never reads source data, never touches the network and always
compiles the committed `data/banks.tsv`; anyone can build the crate without
having the sources.

```sh
kontofux-fints-banks-import \
    --institutes fints_institute.csv \
    --bankleitzahlen blz-aktuell-txt-data.txt \
    --date 2026-12-07 \
    --output crates/kontofux-fints-banks/data/banks.tsv
```

1. **Inputs are files given on the command line.** The tool downloads
   nothing. Obtaining the files is a manual step, because one of them is
   only available to registered products.
2. **Read the Bankleitzahlendatei.** Keep the records with flag `1` (the
   payment service provider that holds the bank code: exactly one per bank
   code) that are not marked as deleted (`D`). Take name, town and BIC.
   Convert from the file's encoding to UTF-8.
3. **Read the institute list.** Per bank code, take the PIN/TAN address and
   version and the security methods. Where a bank code occurs in several
   rows, they must agree on the address, or the tool stops and names the
   rows: a silent choice between two addresses is not acceptable for a
   value that decides where a PIN is sent.
4. **Combine.** Every bank code of the Bundesbank file becomes a bank; the
   institute list adds the access data. A bank code that is only in the
   institute list is reported and included with the list's own name. An
   address that is not `https` is reported and left out.
5. **Write** with `kontofux_fints_banks::format::write`: sorted, canonical, with
   `kind	official`, the date the data becomes valid, and one `source` line
   per input with its file name and SHA-256 sum.
6. **Check**: the output is read back with the crate's own reader and must
   load without a skipped line.

Reproducible: the same two inputs and the same date give the same bytes, so
a reviewer who has the inputs can verify a data update, and the `source`
lines say which inputs those were.

The tool will live outside the published crates (`tools/kontofux-fints-banks-import`
in the family's repository), depend on `kontofux-fints-banks` for the format, and have
tests with synthetic input files in the two source formats.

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

The maintainers intend to include the real data in the crate. Whether the
content of the institute list may be redistributed, in which form and under
which conditions, depends on the terms of the product registration with Die
Deutsche Kreditwirtschaft and is **not yet clarified**. Until it is:

- the repository contains only the synthetic sample;
- the crate is not published (`publish = false`);
- no other crate of the family depends on it by default (`kontofux-fints-banking`
  only with its feature `directory`).

Should the terms not allow redistribution, the crate remains useful as it
is: an application that is entitled to the list runs the import itself and
loads the result at run time, or embeds it in its own build.
