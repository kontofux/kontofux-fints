//! The private-file helpers an application keeps its key file with:
//! atomic replacement with private permissions, bounded reads.

use std::fs;
use std::io::ErrorKind;

use kontofux_fints_store_fs::{create_private_directory, read_bounded, write_private_atomic};

use crate::support::{TempDir, files};

#[test]
fn a_file_is_replaced_whole_and_read_back() {
    let temp = TempDir::new();
    let path = temp.path().join("medium.kfxk");

    write_private_atomic(&path, b"first, longer content").unwrap();
    write_private_atomic(&path, b"second").unwrap();

    assert_eq!(read_bounded(&path, 6).unwrap(), b"second");
    assert_eq!(files(temp.path()), ["medium.kfxk"], "no temporary file left behind");
}

#[test]
fn a_leftover_of_a_crashed_writer_is_replaced() {
    let temp = TempDir::new();
    let path = temp.path().join("medium.kfxk");
    fs::write(temp.path().join("medium.kfxk.tmp"), b"half a fi").unwrap();

    write_private_atomic(&path, b"whole").unwrap();

    assert_eq!(read_bounded(&path, 5).unwrap(), b"whole");
    assert_eq!(files(temp.path()), ["medium.kfxk"]);
}

#[test]
fn a_failed_write_leaves_the_old_file() {
    let temp = TempDir::new();
    let path = temp.path().join("medium.kfxk");
    write_private_atomic(&path, b"old").unwrap();
    // A directory in place of the temporary file: the write cannot begin.
    fs::create_dir(temp.path().join("medium.kfxk.tmp")).unwrap();

    assert!(write_private_atomic(&path, b"new").is_err());

    assert_eq!(read_bounded(&path, 3).unwrap(), b"old");
}

#[test]
fn a_file_beyond_the_bound_is_refused() {
    let temp = TempDir::new();
    let path = temp.path().join("medium.kfxk");
    write_private_atomic(&path, b"0123456789").unwrap();

    assert_eq!(read_bounded(&path, 9).unwrap_err().kind(), ErrorKind::FileTooLarge);
    assert_eq!(read_bounded(&path, 10).unwrap(), b"0123456789");
}

#[test]
fn only_a_regular_file_is_read() {
    let temp = TempDir::new();

    assert_eq!(read_bounded(&temp.path().join("missing"), 9).unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(read_bounded(temp.path(), 9).unwrap_err().kind(), ErrorKind::InvalidInput);
}

#[test]
fn a_private_directory_is_created_with_its_parents() {
    let temp = TempDir::new();
    let directory = temp.path().join("a").join("b");

    create_private_directory(&directory).unwrap();
    create_private_directory(&directory).unwrap();

    assert!(directory.is_dir());
}

#[cfg(unix)]
#[test]
fn the_file_is_private_from_the_start() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::new();
    let directory = temp.path().join("keys");
    create_private_directory(&directory).unwrap();
    let path = directory.join("medium.kfxk");
    write_private_atomic(&path, b"secret").unwrap();

    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&directory), 0o700);
    assert_eq!(mode(&path), 0o600);
}
