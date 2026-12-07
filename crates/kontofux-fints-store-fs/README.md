# kontofux-fints-store-fs

A reference file store for the [`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints) client library.

**Status: implemented and tested, small on purpose, optional.** The core
library needs no store: an application can keep the bytes it is handed
itself. A driver that *is* given a store persists at the moments where it
matters (state after every answer, a pending challenge before it is shown, a
write-ahead record before an order is sent); `../kontofux-fints/docs/ARCHITECTURE.md`
§11.1 describes that design and its failure matrix. This crate is the
simplest store that keeps the contract:

- one file per access, replaced atomically (temporary file, `fsync`, rename,
  `fsync` of the directory);
- compare-and-swap on the record's generation under an exclusive advisory
  lock, so a stale writer fails instead of overwriting (readers share it);
- directory mode `0700` (an existing directory open to others is restricted),
  file mode `0600`, on Unix; elsewhere keep the directory in the user's
  profile;
- bounded reads; no secrets are ever in a record.

The same atomic, durable, private replacement and the bounded read are
public for an application's other files at rest, above all a RAH-10 key
file of `kontofux-fints-keys`: `write_private_atomic`, `read_bounded`,
`create_private_directory`.

It does **not** encrypt. A record contains personal and payment data, and
the file name contains the user's login in hexadecimal. An application that
encrypts its other data implements `kontofux_fints::blocking::Store` (two methods) on
its own database instead.

```rust,no_run
use kontofux_fints::blocking::Access;
use kontofux_fints_store_fs::FileStore;

# fn demo<T: kontofux_fints::blocking::Transport>(setup: kontofux_fints::setup::Setup, transport: T) -> Result<(), kontofux_fints::Error> {
let store = FileStore::open("/path/to/app-data/bank").map_err(kontofux_fints::Error::Store)?;
let access = Access::builder(setup, transport).store(store).load()?;
# let _ = access;
# Ok(())
# }
```

For the async driver, wrap it in `kontofux_fints::client::BlockingStore` on a thread
that may block, or implement `kontofux_fints::client::Store` with the runtime's own
means of running blocking work.

Minimum supported Rust version: 1.89 (file locks of the standard library).
It forbids `unsafe` and depends on nothing but `kontofux-fints`. Tests use temporary
directories only.

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. It belongs to the stable
tier of the family (`kontofux-fints` docs/API.md §2): from the first release
on, its public API follows semantic versioning.

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
