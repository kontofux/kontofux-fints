//! [`FileStore`]: one record file per access, its lock, and the
//! compare-and-swap of [`Store::replace`].

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use kontofux_fints::blocking::Store;
use kontofux_fints::setup::AccessId;
use kontofux_fints::store::{Durability, Error, Generation, Kind, Record};

use crate::file::{
    create_private_directory, private_file, read_bounded, remove_if_present, replace_with, sync_directory,
};
use crate::record::{self, HEADER_LEN};

/// The largest record accepted unless configured otherwise: as much as the
/// library ever writes, with room to spare.
pub const DEFAULT_MAX_RECORD_LEN: u64 = 64 * 1024 * 1024;

/// Keeps one record per access as a file in a directory.
///
/// See the crate documentation for the guarantees and their limits.
#[derive(Debug, Clone)]
pub struct FileStore {
    directory: PathBuf,
    max_record_len: u64,
}

fn io_error(error: io::Error) -> Error {
    Error::new(Kind::Io).with_source(error)
}

/// How a lock is shared.
#[derive(Debug, Clone, Copy)]
enum Sharing {
    /// Readers: any number at a time, no writer.
    Shared,
    /// One writer, nobody else.
    Exclusive,
}

/// The lock of one access, released when the value is dropped.
struct Lock(File);

impl Lock {
    fn acquire(path: &Path, sharing: Sharing) -> Result<Self, Error> {
        let file = private_file().read(true).write(true).create(true).truncate(false).open(path).map_err(io_error)?;
        let locked = match sharing {
            Sharing::Shared => file.try_lock_shared(),
            Sharing::Exclusive => file.try_lock(),
        };
        match locked {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err(Error::new(Kind::Busy)),
            Err(fs::TryLockError::Error(error)) => return Err(io_error(error)),
        }
        still_in_place(&file, path)?;
        Ok(Self(file))
    }
}

/// Whether the locked `file` is still the lock file at `path`: the lock
/// file of a removed access is removed under the lock (on Unix), so a
/// process that opened it just before holds a lock nobody else sees. It
/// is [`Kind::Busy`] then, and its next attempt opens the new lock file.
#[cfg(unix)]
fn still_in_place(file: &File, path: &Path) -> Result<(), Error> {
    use std::os::unix::fs::MetadataExt;
    let held = file.metadata().map_err(io_error)?;
    match fs::metadata(path) {
        Ok(current) if (current.dev(), current.ino()) == (held.dev(), held.ino()) => Ok(()),
        Ok(_) => Err(Error::new(Kind::Busy)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Error::new(Kind::Busy)),
        Err(error) => Err(io_error(error)),
    }
}

/// Lock files are never removed on other platforms.
#[cfg(not(unix))]
fn still_in_place(_file: &File, _path: &Path) -> Result<(), Error> {
    Ok(())
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Closing the file releases the lock as well; this only makes the
        // moment explicit. There is nothing to do about a failure.
        let _ = self.0.unlock();
    }
}

impl FileStore {
    /// A store in `directory`, which is created (for its owner only) if it
    /// does not exist; an existing one is restricted to its owner
    /// ([`crate::create_private_directory`]). Give it a directory of the
    /// application's own.
    ///
    /// # Errors
    ///
    /// [`Error`] if the directory cannot be created or restricted to its owner.
    pub fn open(directory: impl Into<PathBuf>) -> Result<Self, Error> {
        let directory = directory.into();
        create_private_directory(&directory).map_err(io_error)?;
        Ok(Self { directory, max_record_len: DEFAULT_MAX_RECORD_LEN })
    }

    /// Replaces the largest record the store reads or writes
    /// ([`DEFAULT_MAX_RECORD_LEN`]).
    #[must_use]
    pub fn with_max_record_len(mut self, max_record_len: u64) -> Self {
        self.max_record_len = max_record_len;
        self
    }

    /// The directory of the store.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The file that holds the record of `access`, whether it exists or
    /// not. Its name contains the user's login in hexadecimal.
    pub fn record_path(&self, access: &AccessId) -> PathBuf {
        self.path(access, "hbci")
    }

    /// Deletes the record of `access`, and on Unix its lock file, for an
    /// application that removes the access altogether. Returns whether
    /// there was a record.
    ///
    /// The record's orders in doubt and its pending challenge go with it.
    /// **Only for an access that nothing uses any more:** a new record
    /// starts with the first generation again, so an `Access` that still
    /// holds the old one could overwrite it unnoticed.
    ///
    /// # Errors
    ///
    /// [`Error`] if the files cannot be removed; what is left is then still a valid record or none.
    pub fn remove(&mut self, access: &AccessId) -> Result<bool, Error> {
        let lock_path = self.path(access, "lock");
        let _lock = Lock::acquire(&lock_path, Sharing::Exclusive)?;
        let removed = remove_if_present(&self.record_path(access)).map_err(io_error)?;
        // Its name carries the login as well. Elsewhere a lock file that is
        // open in another process may not be removable, and a process
        // could not tell a removed one from its own (`still_in_place`).
        #[cfg(unix)]
        remove_if_present(&lock_path).map_err(io_error)?;
        sync_directory(&self.directory).map_err(io_error)?;
        Ok(removed)
    }

    fn path(&self, access: &AccessId, extension: &str) -> PathBuf {
        // At most 95 bytes: 190 characters, well within a file name.
        let key = access.to_bytes();
        let mut name =
            String::with_capacity(key.len().saturating_mul(2).saturating_add(1).saturating_add(extension.len()));
        for byte in key {
            name.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
            name.push(char::from_digit(u32::from(byte & 0x0F), 16).unwrap_or('0'));
        }
        name.push('.');
        name.push_str(extension);
        self.directory.join(name)
    }

    /// Reads the record file at `path`, bounded by the configured maximum.
    fn read(&self, path: &Path) -> Result<Option<Record>, Error> {
        match read_bounded(path, self.max_record_len.saturating_add(HEADER_LEN)) {
            Ok(content) => record::parse(&content).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::FileTooLarge => Err(Error::new(Kind::TooLarge)),
            Err(error) => Err(io_error(error)),
        }
    }

    /// Replaces the record file at `path` with `record`. A failure after
    /// the rename is reported although the new record is in place: it is
    /// not known to be durable, and the driver must not treat it as stored
    /// (see the crate documentation).
    fn write(&self, path: &Path, record: &Record) -> Result<(), Error> {
        if u64::try_from(record.bytes().len()).unwrap_or(u64::MAX) > self.max_record_len {
            return Err(Error::new(Kind::TooLarge));
        }
        replace_with(path, |file| record::write(file, record)).map_err(io_error)
    }
}

impl Store for FileStore {
    fn load(&mut self, access: &AccessId) -> Result<Option<Record>, Error> {
        let _lock = Lock::acquire(&self.path(access, "lock"), Sharing::Shared)?;
        self.read(&self.record_path(access))
    }

    /// Every write is made durable (`fsync` of the file and the directory),
    /// whatever its [`Durability`]: always enough, and a file store gains
    /// little from deferring it.
    fn replace(
        &mut self,
        access: &AccessId,
        expected: Option<Generation>,
        record: &Record,
        _durability: Durability,
    ) -> Result<(), Error> {
        let _lock = Lock::acquire(&self.path(access, "lock"), Sharing::Exclusive)?;
        let path = self.record_path(access);
        let current = self.read(&path)?.map(|record| record.generation());
        if current != expected {
            return Err(Error::new(Kind::Conflict));
        }
        self.write(&path, record)
    }
}
