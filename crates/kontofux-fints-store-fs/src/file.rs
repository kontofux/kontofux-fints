//! Private files: a directory for its owner only, the atomic and durable
//! replacement of a file only its owner may read, and bounded reads. The
//! record files of [`crate::FileStore`] are written with these, and an
//! application keeps its other small secrets-at-rest with them, above all a
//! RAH-10 key file (`kontofux-fints-keys`).

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Creates `directory`, and its parents, for its owner only (mode `0700` on
/// Unix).
///
/// An existing directory that other users may access (any of the mode bits
/// `0o077` set) is restricted to its owner, so that the names of the files
/// in it (the record files carry the user's login) stay private as well;
/// if that is not allowed (the directory belongs to somebody else), this
/// fails. Give it a directory of the application's own, never a shared
/// one.
///
/// On other platforms the directory gets the permissions it inherits: keep
/// it inside the user's profile (on Windows below `%LOCALAPPDATA%`), whose
/// access control list admits the user only.
///
/// # Errors
///
/// The I/O error of creating the directory or of restricting its permissions.
pub fn create_private_directory(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory)?;
    restrict_to_owner(directory)
}

#[cfg(unix)]
fn restrict_to_owner(directory: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(directory)?.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        fs::set_permissions(directory, fs::Permissions::from_mode(mode & !0o077))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn restrict_to_owner(_directory: &Path) -> io::Result<()> {
    Ok(())
}

/// Replaces the file at `path` with `bytes`, atomically and durably, as a
/// file only its owner may read and write (mode `0600` on Unix, from the
/// moment it exists).
///
/// The bytes go to `<path>.tmp` in the same directory (created anew: a
/// symbolic link in its place is not followed), are flushed to the device
/// (`fsync`), renamed over `path`, and the directory is flushed as well
/// (on Unix). After a crash `path` holds the old content or the new one,
/// never a mixture; a leftover `<path>.tmp` of a crashed writer is removed
/// by the next write.
///
/// This is how to store a RAH-10 key file: write it before a key change is
/// sent and after every dialog (the signature counter), so that a torn or
/// lost write cannot lock the user out.
///
/// The directory must exist ([`create_private_directory`]). Writers of the
/// same `path` must not run at the same time: this function does not
/// coordinate them ([`crate::FileStore`] holds a lock for that).
///
/// # Errors
///
/// Any I/O error. An error after the rename (the directory could not be
/// flushed) means that the new content is in place but not known to be
/// durable.
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace_with(path, |file| file.write_all(bytes))
}

/// [`write_private_atomic`] with the content written by `fill`.
pub(crate) fn replace_with(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let temporary = temporary_path(path)?;
    remove_if_present(&temporary)?;
    let written = (|| {
        // `create_new` refuses a path that exists, also a symbolic link.
        let mut file = private_file().write(true).create_new(true).open(&temporary)?;
        fill(&mut file)?;
        file.sync_all()
    })()
    .and_then(|()| fs::rename(&temporary, path));
    if let Err(error) = written {
        // Do not leave the attempt behind.
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    sync_directory(path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new(".")))
}

/// Reads the whole file at `path`, refusing it with
/// [`io::ErrorKind::FileTooLarge`] if it is longer than `max_len` bytes,
/// before it is read and again while reading (it may grow meanwhile).
///
/// Only a regular file is read: anything else (a directory, a device, a
/// pipe) is [`io::ErrorKind::InvalidInput`]. A missing file is
/// [`io::ErrorKind::NotFound`].
///
/// # Errors
///
/// The I/O error of opening or reading; [`io::ErrorKind::InvalidInput`] for something other than a
/// regular file, [`io::ErrorKind::FileTooLarge`] for a file longer than `max_len`.
pub fn read_bounded(path: &Path, max_len: u64) -> io::Result<Vec<u8>> {
    // Checked before opening as well: opening a pipe can block.
    regular_file(&fs::metadata(path)?)?;
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    regular_file(&metadata)?;
    if metadata.len() > max_len {
        return Err(too_large());
    }
    let mut content = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    file.take(max_len.saturating_add(1)).read_to_end(&mut content)?;
    if u64::try_from(content.len()).unwrap_or(u64::MAX) > max_len {
        return Err(too_large());
    }
    Ok(content)
}

fn regular_file(metadata: &fs::Metadata) -> io::Result<()> {
    if metadata.is_file() { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")) }
}

fn too_large() -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, "the file is larger than allowed")
}

/// Options for a file only its owner may read and write.
pub(crate) fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

/// Removes the file at `path`; a missing one is fine.
pub(crate) fn remove_if_present(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Flushes the directory entries of `directory` (a rename, a removal) to
/// the device.
pub(crate) fn sync_directory(directory: &Path) -> io::Result<()> {
    // A directory cannot be opened for this on every platform; where it
    // cannot, the rename is as durable as the platform makes it.
    #[cfg(unix)]
    File::open(directory)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = directory;
    Ok(())
}

/// `<path>.tmp`: the temporary file of a replacement of `path`.
fn temporary_path(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file path"))?;
    let mut temporary = OsString::from(name);
    temporary.push(".tmp");
    Ok(path.with_file_name(temporary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_temporary_file_is_next_to_the_target() {
        assert_eq!(temporary_path(Path::new("/a/b/keys.kfx")).unwrap(), Path::new("/a/b/keys.kfx.tmp"));
        assert_eq!(temporary_path(Path::new("keys")).unwrap(), Path::new("keys.tmp"));
        assert_eq!(temporary_path(Path::new("/")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}
