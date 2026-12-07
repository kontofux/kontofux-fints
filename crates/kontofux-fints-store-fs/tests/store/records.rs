//! The file store on real files.

use std::fs::{self, File};
use std::path::Path;

use kontofux_fints::blocking::{Access, Store, Transport};
use kontofux_fints::setup::{AccessId, Product, Setup};
use kontofux_fints::store::{Durability, Generation, Kind, Record};
use kontofux_fints::transport::{self, Delivery};
use kontofux_fints::types::{BankCode, ProductId, UserId};
use kontofux_fints_store_fs::FileStore;
use kontofux_fints_testkit::env::InsecureCountingEntropy;

use crate::support::{TempDir, files};

fn access(user: &str) -> AccessId {
    AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new(user).unwrap(), None)
}

fn record(generation: u64, bytes: &[u8]) -> Record {
    Record::new(Generation::new(generation), bytes.to_vec())
}

#[test]
fn a_record_is_stored_and_replaced_generation_by_generation() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    assert!(store.load(&user).unwrap().is_none());

    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));
    store.replace(&user, Some(Generation::new(1)), &record(2, b"second, longer"), Durability::Required).unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(2, b"second, longer")));
    // A shorter record leaves nothing of the longer one behind.
    store.replace(&user, Some(Generation::new(2)), &record(3, b"3"), Durability::Required).unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(3, b"3")));

    // Another instance on the same directory, as after a restart.
    assert_eq!(temp.store().load(&user).unwrap(), Some(record(3, b"3")));
    // No temporary file is left behind.
    assert!(files(store.directory()).iter().all(|name| !name.ends_with(".tmp")), "{:?}", files(store.directory()));
}

#[test]
fn a_stale_writer_fails_and_changes_nothing() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();

    for expected in [None, Some(Generation::new(2)), Some(Generation::new(0))] {
        let error = store.replace(&user, expected, &record(9, b"stale"), Durability::Required).unwrap_err();
        assert_eq!(error.kind(), Kind::Conflict, "{expected:?}");
    }
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));
    // A record that does not exist cannot be replaced either.
    let error =
        store.replace(&access("nobody"), Some(Generation::new(1)), &record(2, b"x"), Durability::Required).unwrap_err();
    assert_eq!(error.kind(), Kind::Conflict);
    assert!(store.load(&access("nobody")).unwrap().is_none());
}

#[test]
fn each_access_has_its_own_record() {
    let temp = TempDir::new();
    let mut store = temp.store();
    store.replace(&access("alice"), None, &record(1, b"a"), Durability::Required).unwrap();
    store.replace(&access("bob"), None, &record(1, b"b"), Durability::Required).unwrap();
    assert_eq!(store.load(&access("alice")).unwrap(), Some(record(1, b"a")));
    assert_eq!(store.load(&access("bob")).unwrap(), Some(record(1, b"b")));

    // The file name is the canonical access id in hexadecimal: safe for any
    // file system whatever the login contains.
    let weird = AccessId::new(BankCode::germany("10010010").unwrap(), UserId::new("../a b/ü").unwrap(), None);
    store.replace(&weird, None, &record(1, b"w"), Durability::Required).unwrap();
    let name = store.record_path(&weird).file_name().unwrap().to_str().unwrap().to_owned();
    assert!(name.ends_with(".hbci") && name.len() <= 2 * AccessId::MAX_BYTES + 5, "{name}");
    assert!(name.trim_end_matches(".hbci").bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
    assert_eq!(store.record_path(&weird).parent().unwrap(), store.directory());

    assert!(store.remove(&access("alice")).unwrap());
    assert!(!store.remove(&access("alice")).unwrap());
    assert!(store.load(&access("alice")).unwrap().is_none());
    assert_eq!(store.load(&access("bob")).unwrap(), Some(record(1, b"b")));
}

#[test]
fn a_locked_store_is_busy_not_blocked() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();

    // Another process (here: another open file) holds the lock of this access.
    let lock_path = store.record_path(&user).with_extension("lock");
    let other = File::options().read(true).write(true).open(&lock_path).unwrap();
    other.lock().unwrap();
    assert_eq!(store.load(&user).unwrap_err().kind(), Kind::Busy);
    let error =
        store.replace(&user, Some(Generation::new(1)), &record(2, b"second"), Durability::Required).unwrap_err();
    assert_eq!(error.kind(), Kind::Busy);
    assert_eq!(store.remove(&user).unwrap_err().kind(), Kind::Busy);
    // The lock of one access does not concern another.
    assert!(store.load(&access("other")).unwrap().is_none());

    other.unlock().unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));
}

#[test]
fn readers_share_the_lock_and_keep_writers_out() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();

    // Another process is reading the record of this access.
    let lock_path = store.record_path(&user).with_extension("lock");
    let reader = File::options().read(true).write(true).open(&lock_path).unwrap();
    reader.lock_shared().unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));
    let error =
        store.replace(&user, Some(Generation::new(1)), &record(2, b"second"), Durability::Required).unwrap_err();
    assert_eq!(error.kind(), Kind::Busy);

    reader.unlock().unwrap();
    store.replace(&user, Some(Generation::new(1)), &record(2, b"second"), Durability::Required).unwrap();
}

#[cfg(unix)]
#[test]
fn removing_an_access_leaves_no_file_with_its_login() {
    let temp = TempDir::new();
    let mut store = temp.store();
    store.replace(&access("alice"), None, &record(1, b"a"), Durability::Required).unwrap();
    store.replace(&access("bob"), None, &record(1, b"b"), Durability::Required).unwrap();
    let alice = store.record_path(&access("alice")).file_stem().unwrap().to_str().unwrap().to_owned();

    assert!(store.remove(&access("alice")).unwrap());

    assert!(files(store.directory()).iter().all(|name| !name.starts_with(&alice)), "{:?}", files(store.directory()));
    assert_eq!(store.load(&access("bob")).unwrap(), Some(record(1, b"b")));
    // The access can be set up again.
    store.replace(&access("alice"), None, &record(1, b"again"), Durability::Required).unwrap();
    assert_eq!(store.load(&access("alice")).unwrap(), Some(record(1, b"again")));
}

#[test]
fn damaged_and_oversized_files_are_refused() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"0123456789"), Durability::Required).unwrap();
    let path = store.record_path(&user);

    // Cut off, as after a write that bypassed the store.
    let content = fs::read(&path).unwrap();
    fs::write(&path, &content[..content.len() - 1]).unwrap();
    assert_eq!(store.load(&user).unwrap_err().kind(), Kind::Corrupt);
    // A damaged record is not silently replaced: the generation cannot be compared.
    assert_eq!(
        store.replace(&user, Some(Generation::new(1)), &record(2, b"x"), Durability::Required).unwrap_err().kind(),
        Kind::Corrupt
    );

    fs::write(&path, b"something else entirely").unwrap();
    assert_eq!(store.load(&user).unwrap_err().kind(), Kind::Corrupt);

    // Larger than allowed: refused before reading, and never written.
    fs::write(&path, &content).unwrap();
    let mut small = temp.store().with_max_record_len(9);
    assert_eq!(small.load(&user).unwrap_err().kind(), Kind::TooLarge);
    let error = small.replace(&access("other"), None, &record(1, b"0123456789"), Durability::Required).unwrap_err();
    assert_eq!(error.kind(), Kind::TooLarge);
    assert!(!small.record_path(&access("other")).exists());
    assert_eq!(temp.store().with_max_record_len(10).load(&user).unwrap(), Some(record(1, b"0123456789")));
}

#[test]
fn a_crash_while_writing_leaves_the_old_record() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();

    // What a writer that died before the rename leaves behind.
    let leftover = store.record_path(&user).with_extension("hbci.tmp");
    fs::write(&leftover, b"half a rec").unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));

    // The next writer cleans up and succeeds.
    store.replace(&user, Some(Generation::new(1)), &record(2, b"second"), Durability::Required).unwrap();
    assert_eq!(store.load(&user).unwrap(), Some(record(2, b"second")));
    assert!(!leftover.exists());
}

#[cfg(unix)]
#[test]
fn files_and_directory_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();
    store.replace(&user, Some(Generation::new(1)), &record(2, b"second"), Durability::Required).unwrap();

    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(store.directory()), 0o700);
    for name in files(store.directory()) {
        assert_eq!(mode(&store.directory().join(&name)), 0o600, "{name}");
    }
    // Nothing is written outside the store's directory.
    assert_eq!(files(temp.path()), ["records"]);
}

#[cfg(unix)]
#[test]
fn an_existing_directory_open_to_others_is_restricted_to_its_owner() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::new();
    let directory = temp.path().join("shared");
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();

    FileStore::open(&directory).unwrap();

    assert_eq!(fs::metadata(&directory).unwrap().permissions().mode() & 0o777, 0o700);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_in_place_of_the_temporary_file_is_not_followed() {
    let temp = TempDir::new();
    let mut store = temp.store();
    let user = access("user");
    let victim = temp.path().join("victim");
    fs::write(&victim, b"untouched").unwrap();
    let temporary = store.record_path(&user).with_extension("hbci.tmp");
    std::os::unix::fs::symlink(&victim, &temporary).unwrap();

    store.replace(&user, None, &record(1, b"first"), Durability::Required).unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"untouched");
    assert_eq!(store.load(&user).unwrap(), Some(record(1, b"first")));
}

/// A transport without a network.
struct Offline;

impl Transport for Offline {
    fn round_trip(&mut self, _request: &[u8]) -> Result<Vec<u8>, transport::Error> {
        Err(transport::Error::new(transport::Kind::Connect, Delivery::NotSent))
    }
}

fn setup() -> Setup {
    Setup::builder(BankCode::germany("10010010").unwrap(), UserId::new("user").unwrap())
        .product(Product::new(ProductId::new("TEST").unwrap(), "1").unwrap())
        .build()
        .unwrap()
}

#[test]
fn a_driver_keeps_its_record_in_the_file_store() {
    let temp = TempDir::new();
    let mut access = Access::builder(setup(), Offline)
        .entropy(InsecureCountingEntropy::default())
        .store(temp.store())
        .load()
        .unwrap();
    assert!(access.orders_in_doubt().is_empty() && access.pending_challenge().is_none());
    access.save().unwrap();
    assert!(access.unsaved().is_none());

    // A new process finds the record, bound to this access.
    let restarted = Access::builder(setup(), Offline)
        .entropy(InsecureCountingEntropy::default())
        .store(temp.store())
        .load()
        .unwrap();
    assert_eq!(restarted.state().access(), Some(setup().access()));
    let stored = temp.store().load(setup().access()).unwrap().unwrap();
    assert_eq!(stored.generation(), Generation::FIRST);
    assert!(stored.bytes().starts_with(b"HBCIR"));
}
