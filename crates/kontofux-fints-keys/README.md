# kontofux-fints-keys

RAH-10 key files for the [`kontofux-fints`](https://github.com/kontofux/kontofux-fints/tree/main/crates/kontofux-fints) client
library: the user's software keys, the cryptography of RAH-10 and a
passphrase-protected file to keep them in (FinTS 3.0, Security HBCI B.1.5).

**Status:** implemented. The cryptography and the key file are checked
against known answers made with OpenSSL; the key-management dialogs of the
core (first key request, first submission with the INI letter, signature-id
synchronisation, key change, lock) run with real keys against the testkit's
mock bank, with both drivers (`tests/api`). `examples/keyfile.rs` shows the
whole life of a key file offline; `docs/GUIDE.md` of the core explains it
("Key files (RAH-10)").

PIN/TAN needs nothing from this crate. An application that offers key
files adds it and passes `UnlockedKeyFile::credentials()` wherever the core
takes `&Credentials`; the core speaks the protocol (envelope, key
management, signature counter) and calls this crate for the cryptography
through two traits (`kontofux_fints::rah::{Cryptography,
PrivateKey}`).

## Choices

- **Profile: RAH-10 only.** The specification allows RAH-7, RAH-9 (bank
  signature card) and RAH-10 (software key) and nothing else (HBCI B.1.2).
  Cards need hardware; the retired RDH profiles are no longer specified.
- **Cryptography: RustCrypto.** `rsa` 0.10 (constant-time arithmetic; the
  "Marvin" timing advisory RUSTSEC-2023-0071 of earlier releases is fixed;
  raw RSA through `hazmat`, which RAH-10's zero-padded session key needs),
  `sha2`, `aes` + `cbc`, `argon2`, `chacha20poly1305`, `subtle`, `zeroize`.
  `aws-lc-rs` cannot do raw RSA without `unsafe` FFI (crate documentation,
  "Cryptography").
- **The file at rest:** Argon2id (RFC 9106, parameters in the header and
  bounded on reading) and XChaCha20-Poly1305 over the whole medium, header
  as associated data; versioned; secrets erased from memory. The application
  owns the file: this crate reads and writes bytes. Write them atomically,
  durably and with mode `0600` (`kontofux_fints_store_fs::write_private_atomic`,
  crate documentation "The key file on disk"), never with a plain
  `fs::write`: a lost key file after a key change means a lock and a new
  INI letter. An empty passphrase and one key pair for both roles are
  refused; the passphrase is not Unicode-normalised (normalise to NFC in
  the application).
- **Randomness from the caller** (`kontofux_fints::env::Entropy`) for what goes
  into a dialog (PSS salt, new key pairs), so dialogs replay; the key file's
  salt and nonces and RSA blinding always from the operating system, so a
  deterministic source can never repeat a nonce.
- **MSRV 1.89**, above the core's: the RustCrypto releases need it.

Never put a real key into a test or an example: the tests use the synthetic
keys of `tests/vectors/rah` (made with OpenSSL for the tests, see its
README).

## Status and licence

Part of the [kontofux-fints](https://github.com/kontofux/kontofux-fints)
crate family. Pre-release: nothing is published on crates.io yet, and the
library has not yet been used with a real bank. **Tier 2 (unstable):** this
crate is not covered by semantic versioning and may change in any release
(`kontofux-fints` docs/API.md §2).

Licensed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`).
