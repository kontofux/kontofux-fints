//! A reference file store for the [`kontofux_fints`] client library.
//!
//! [`FileStore`] implements [`kontofux_fints::blocking::Store`]: it keeps the record
//! of each access (state, pending challenge and the write-ahead intents of
//! orders, see [`kontofux_fints::store`]) as one file in a directory of the
//! application's choice. It is small on purpose and entirely optional: an
//! application with a database of its own implements the two methods of the
//! trait there instead.
//!
//! ```no_run
//! use kontofux_fints::blocking::Access;
//! use kontofux_fints_store_fs::FileStore;
//! # fn demo<T: kontofux_fints::blocking::Transport>(setup: kontofux_fints::setup::Setup, transport: T) -> Result<(), kontofux_fints::Error> {
//! // A directory that belongs to the application, never a shared one.
//! let store = FileStore::open("/path/to/app-data/bank").map_err(kontofux_fints::Error::Store)?;
//! let access = Access::builder(setup, transport).store(store).load()?;
//! for order in access.orders_in_doubt() {
//!     println!("check the account: {:?} may or may not have been executed", order.order().kind());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # What it guarantees
//!
//! - **Atomic and durable replacement.** A record is written to a temporary
//!   file in the same directory, flushed to the device (`fsync`), renamed
//!   over the old one, and the directory is flushed as well. After a crash
//!   the file is the old record or the new one, never a mixture. Every write
//!   is made durable, whatever its
//!   [`Durability`](kontofux_fints::store::Durability).
//! - **Compare-and-swap.** The generation of the record on disk is compared
//!   with the one the writer expects, under an exclusive advisory lock. A
//!   second process with an outdated copy fails with
//!   [`Kind::Conflict`](kontofux_fints::store::Kind::Conflict) instead of overwriting;
//!   one that arrives while the lock is held fails with
//!   [`Kind::Busy`](kontofux_fints::store::Kind::Busy) instead of waiting. Readers share the lock: two
//!   loads at the same time do not collide, a load and a write do.
//! - **Private files.** On Unix the directory is created with mode `0700`
//!   (an existing one that others may access is restricted to its owner),
//!   files with mode `0600`. On other platforms files and directory get
//!   the permissions they inherit: keep the directory inside the user's
//!   profile (on Windows below `%LOCALAPPDATA%`).
//! - **Bounded reads.** A file larger than the configured maximum is refused
//!   before it is read.
//!
//! # Other private files: the key file
//!
//! The same replacement and the same bounded read are public for an
//! application's other small files at rest:
//! [`write_private_atomic`], [`read_bounded`] and
//! [`create_private_directory`]. Keep a RAH-10 key file
//! (`kontofux-fints-keys`) with them:
//!
//! ```no_run
//! use std::path::Path;
//! use kontofux_fints_store_fs::{create_private_directory, read_bounded, write_private_atomic};
//! # fn demo(bytes_of_the_key_file: &[u8]) -> std::io::Result<()> {
//! let directory = Path::new("/path/to/app-data/keys");
//! create_private_directory(directory)?;
//! let path = directory.join("medium.kfxk");
//! // After creating it, before a key change is sent, after every dialog:
//! write_private_atomic(&path, bytes_of_the_key_file)?;
//! // When the application starts (a key file is at most 1 MiB):
//! let bytes = read_bounded(&path, 1024 * 1024)?;
//! # let _ = bytes;
//! # Ok(())
//! # }
//! ```
//!
//! # What it does not do
//!
//! - **No encryption.** A record holds no secrets (no PIN, no TAN, no keys),
//!   but it does hold personal and payment data: the user's login in the
//!   file *name* (hexadecimal), account data and a pending order in the
//!   file. An application that encrypts its other data should store the
//!   records there instead, or keep this directory on an encrypted volume.
//! - **No protection against other writers that ignore the lock.** The lock
//!   is advisory: it coordinates processes that use this store.
//! - **No network file systems.** Locks and atomic renames are only as good
//!   as the file system; use a local one.
//! - **No certainty after a failed directory flush.** If the device fails
//!   between the rename and the flush of the directory, the write is
//!   reported as failed although the new record is in place (and may or may
//!   not survive a power loss). The driver then stays on the safe side: an
//!   order is not sent, and its later writes fail with
//!   [`Kind::Conflict`](kontofux_fints::store::Kind::Conflict) until the access is loaded again
//!   (`kontofux-fints`'s docs/ARCHITECTURE.md §11.1, row 16).
//! - **No waiting and no stale locks.** The lock is held for one read or
//!   one replacement, never across a bank dialog, and the operating system
//!   releases it when its process ends, however it ends. The lock *file*
//!   stays, empty and reused, until [`FileStore::remove`] (on Unix; on
//!   other platforms it stays).
//!
//! # File format
//!
//! ```text
//! <directory>/<hex of AccessId::to_bytes()>.hbci      the record
//! <directory>/<hex of AccessId::to_bytes()>.lock      empty; carries the lock
//! <directory>/<hex of AccessId::to_bytes()>.hbci.tmp  only while writing
//!
//! record file:  "HBFS"  version: u8 = 1  generation: u64  length: u64  bytes
//! ```
//!
//! Integers are big-endian. `bytes` is the record exactly as the driver
//! handed it over; this crate never looks inside.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// Overflow is an error here, never a wrapped or saturated value: money,
// dates, lengths and counters are computed with checked arithmetic, and a
// bounded computation says why it is bounded. Library code
// only: tests compute freely.
#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

mod file;
mod record;
mod store;

pub use crate::file::{create_private_directory, read_bounded, write_private_atomic};
pub use crate::store::{DEFAULT_MAX_RECORD_LEN, FileStore};

/// Not part of the API: the entry points of the fuzz targets (`fuzz/` in
/// the repository). They may change or go away in any release.
#[doc(hidden)]
pub mod fuzzing {
    /// Reads `content` as a record file and, if it is one, writes the
    /// record again: the fuzz target checks that this gives `content` back.
    pub fn record_file(content: &[u8]) -> Option<Vec<u8>> {
        let record = crate::record::parse(content).ok()?;
        let mut written = Vec::new();
        crate::record::write(&mut written, &record).ok()?;
        Some(written)
    }
}

/// The code in the README is compiled with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
mod readme {}
