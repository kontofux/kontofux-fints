//! The envelope of a key file, format version 1 (crate documentation, "The
//! key file"): the header, the key derived from the passphrase with
//! Argon2id, and XChaCha20-Poly1305 with the header as associated data.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{AeadInOut, KeyInit, Tag, XChaCha20Poly1305, XNonce};
use kontofux_fints::env::{Entropy, OsEntropy};
use zeroize::Zeroizing;

use super::params::{KdfParams, KeyFileError, Passphrase};
use super::reader::Reader;

/// The first bytes of every key file.
const MAGIC: &[u8; 4] = b"KFXK";
/// The format version this release reads and writes.
const VERSION: u8 = 1;
/// The derivation: Argon2id, version 1.3 (RFC 9106).
const KDF_ARGON2ID: u8 = 1;
/// The encryption: XChaCha20-Poly1305.
const AEAD_XCHACHA20_POLY1305: u8 = 1;
/// The salt lengths a file may have; new files get [`SALT_LEN`].
const SALT_LENGTHS: std::ops::RangeInclusive<usize> = 16..=64;
/// The salt length of new files.
const SALT_LEN: usize = 32;
/// The nonce length of XChaCha20-Poly1305.
const NONCE_LEN: usize = 24;
/// The tag length of Poly1305.
const TAG_LEN: usize = 16;
/// The length of the derived key.
const KEY_LEN: usize = 32;
/// The largest key file: far above what a medium needs (four key pairs of
/// 4096 bits are about 10 KiB), small enough to read without concern.
pub(super) const MAX_FILE_LEN: usize = 1024 * 1024;

/// The key of a file, derived from its passphrase, with what the header
/// records of the derivation. The derived key is erased when dropped.
pub(super) struct Protection {
    params: KdfParams,
    salt: Vec<u8>,
    key: Zeroizing<[u8; KEY_LEN]>,
}

impl Protection {
    /// Protection by `passphrase` with a fresh salt from the operating
    /// system.
    ///
    /// Never from the caller's entropy source: that one may be
    /// deterministic (dialogs replay with one), and a salt repeated with the
    /// same passphrase repeats the derived key, so that a repeated nonce
    /// would reuse a keystream ([`Protection::seal`]).
    pub(super) fn new(passphrase: &Passphrase, params: KdfParams) -> Result<Self, KeyFileError> {
        Self::salted(passphrase, params, &mut OsEntropy)
    }

    /// Protection by `passphrase` with a fresh salt from `entropy`.
    fn salted(passphrase: &Passphrase, params: KdfParams, entropy: &mut dyn Entropy) -> Result<Self, KeyFileError> {
        let mut salt = vec![0; SALT_LEN];
        entropy.fill(&mut salt).map_err(|_| KeyFileError::Entropy)?;
        Self::derive(passphrase, params, salt)
    }

    /// Argon2id of `passphrase` with `params` and `salt` (RFC 9106).
    fn derive(passphrase: &Passphrase, params: KdfParams, salt: Vec<u8>) -> Result<Self, KeyFileError> {
        let argon_params = Params::new(params.memory_kib(), params.iterations(), params.parallelism(), Some(KEY_LEN))
            .map_err(|_| KeyFileError::UnsupportedParameters)?;
        let mut key = Zeroizing::new([0; KEY_LEN]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params)
            .hash_password_into(passphrase.expose(), &salt, key.as_mut_slice())
            .map_err(|_| KeyFileError::UnsupportedParameters)?;
        Ok(Self { params, salt, key })
    }

    /// The header for a file encrypted with `nonce`: everything before the
    /// ciphertext, and so its associated data.
    fn header(&self, nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
        let mut header = Vec::with_capacity(self.salt.len().saturating_add(21 + NONCE_LEN));
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&[VERSION, KDF_ARGON2ID]);
        for value in [self.params.memory_kib(), self.params.iterations(), self.params.parallelism()] {
            header.extend_from_slice(&value.to_be_bytes());
        }
        // The salt is 16 to 64 bytes long (`SALT_LENGTHS`), so its length
        // fits the one byte the format has for it.
        header.push(u8::try_from(self.salt.len()).unwrap_or(u8::MAX));
        header.extend_from_slice(&self.salt);
        header.push(AEAD_XCHACHA20_POLY1305);
        header.extend_from_slice(nonce);
        header
    }

    /// The file: the header with a fresh nonce from the operating system,
    /// then `plaintext` encrypted (in place: the buffer, erased when dropped,
    /// never holds a copy of the plaintext elsewhere) and the tag.
    ///
    /// XChaCha20-Poly1305 must never encrypt twice with one key and nonce:
    /// that leaks the keystream and the Poly1305 key, and with them the
    /// means to forge a file (and so to swap the bank keys the user
    /// trusts). The 24-byte nonce is random, which keeps a repetition
    /// negligible; the caller's entropy source, which may be deterministic,
    /// is never used for it.
    pub(super) fn seal(&self, plaintext: Zeroizing<Vec<u8>>) -> Result<Vec<u8>, KeyFileError> {
        self.seal_with(plaintext, &mut OsEntropy)
    }

    /// [`Protection::seal`] with the nonce from `entropy`.
    fn seal_with(&self, mut plaintext: Zeroizing<Vec<u8>>, entropy: &mut dyn Entropy) -> Result<Vec<u8>, KeyFileError> {
        let mut nonce = [0; NONCE_LEN];
        entropy.fill(&mut nonce).map_err(|_| KeyFileError::Entropy)?;
        let mut file = self.header(&nonce);
        let total = file.len().checked_add(plaintext.len()).and_then(|len| len.checked_add(TAG_LEN));
        if total.is_none_or(|total| total > MAX_FILE_LEN) {
            return Err(KeyFileError::TooLarge);
        }
        let tag = self
            .cipher()?
            .encrypt_inout_detached(&XNonce::from(nonce), &file, plaintext.as_mut_slice().into())
            .map_err(|_| KeyFileError::TooLarge)?;
        file.extend_from_slice(&plaintext);
        file.extend_from_slice(&tag);
        Ok(file)
    }

    fn cipher(&self) -> Result<XChaCha20Poly1305, KeyFileError> {
        XChaCha20Poly1305::new_from_slice(self.key.as_slice()).map_err(|_| KeyFileError::UnsupportedParameters)
    }
}

/// Opens the file `bytes` with `passphrase`: its protection, for writing it
/// back, and the plaintext, erased when dropped.
///
/// Untrusted input. Checked in this order, each before anything costly: the
/// size, the magic, the version, the derivation and its parameters, the
/// salt length, the encryption; only then is the key derived, and a wrong
/// passphrase and any change of the file fail alike at the tag.
pub(super) fn open(bytes: &[u8], passphrase: &Passphrase) -> Result<(Protection, Zeroizing<Vec<u8>>), KeyFileError> {
    if bytes.len() > MAX_FILE_LEN {
        return Err(KeyFileError::TooLarge);
    }
    let header = Header::parse(bytes)?;
    let protection = Protection::derive(passphrase, header.params, header.salt.to_vec())?;
    let (ciphertext, tag) = header
        .ciphertext
        .split_at_checked(header.ciphertext.len().saturating_sub(TAG_LEN))
        .ok_or(KeyFileError::NotAKeyFile)?;
    let tag = Tag::try_from(tag).map_err(|_| KeyFileError::NotAKeyFile)?;
    let mut plaintext = Zeroizing::new(ciphertext.to_vec());
    protection
        .cipher()?
        .decrypt_inout_detached(&XNonce::from(header.nonce), header.associated, plaintext.as_mut_slice().into(), &tag)
        .map_err(|_| KeyFileError::WrongPassphrase)?;
    Ok((protection, plaintext))
}

/// The parts of a file's header, checked.
struct Header<'a> {
    params: KdfParams,
    salt: &'a [u8],
    nonce: [u8; NONCE_LEN],
    /// Everything before the ciphertext.
    associated: &'a [u8],
    /// The ciphertext and the tag.
    ciphertext: &'a [u8],
}

impl<'a> Header<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, KeyFileError> {
        let mut reader = Reader::new(bytes, KeyFileError::NotAKeyFile);
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(KeyFileError::NotAKeyFile);
        }
        let version = reader.byte()?;
        if version != VERSION {
            return Err(KeyFileError::UnsupportedVersion(version));
        }
        if reader.byte()? != KDF_ARGON2ID {
            return Err(KeyFileError::UnsupportedParameters);
        }
        let params = KdfParams::new(reader.u32()?, reader.u32()?, reader.u32()?)?;
        let salt_len = usize::from(reader.byte()?);
        if !SALT_LENGTHS.contains(&salt_len) {
            return Err(KeyFileError::UnsupportedParameters);
        }
        let salt = reader.take(salt_len)?;
        if reader.byte()? != AEAD_XCHACHA20_POLY1305 {
            return Err(KeyFileError::UnsupportedParameters);
        }
        let nonce = reader.take(NONCE_LEN)?.try_into().map_err(|_| KeyFileError::NotAKeyFile)?;
        let ciphertext = reader.take_rest();
        if ciphertext.len() < TAG_LEN {
            return Err(KeyFileError::NotAKeyFile);
        }
        let header_len = bytes.len().checked_sub(ciphertext.len()).ok_or(KeyFileError::NotAKeyFile)?;
        let associated = bytes.get(..header_len).ok_or(KeyFileError::NotAKeyFile)?;
        Ok(Self { params, salt, nonce, associated, ciphertext })
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::env::EntropyError;
    use kontofux_fints_testkit::env::FailingEntropy;

    use super::*;

    struct Counting(u8);

    impl Entropy for Counting {
        fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
            for byte in buffer {
                self.0 = self.0.wrapping_add(1);
                *byte = self.0;
            }
            Ok(())
        }
    }

    fn params() -> KdfParams {
        KdfParams::new(KdfParams::MIN_MEMORY_KIB, KdfParams::MIN_ITERATIONS, 1).unwrap()
    }

    fn passphrase() -> Passphrase {
        Passphrase::new("passphrase".to_owned()).unwrap()
    }

    #[test]
    fn a_sealed_plaintext_opens_with_the_same_passphrase() {
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        let file = protection.seal_with(Zeroizing::new(b"medium".to_vec()), &mut Counting(100)).unwrap();
        let (reopened, plaintext) = open(&file, &passphrase()).unwrap();
        assert_eq!(plaintext.as_slice(), b"medium");
        assert_eq!(*reopened.key, *protection.key, "the same key, derived again");
    }

    #[test]
    fn the_salt_and_the_nonce_go_into_the_header_as_drawn() {
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        assert_eq!(protection.salt, (1..=32).collect::<Vec<u8>>());
        let file = protection.seal_with(Zeroizing::new(Vec::new()), &mut Counting(100)).unwrap();
        let nonce = file.get(52..76).unwrap();
        assert_eq!(nonce, (101..=124).collect::<Vec<u8>>());
    }

    #[test]
    fn the_public_constructors_draw_salt_and_nonce_from_the_operating_system() {
        let (first, second) =
            (Protection::new(&passphrase(), params()).unwrap(), Protection::new(&passphrase(), params()).unwrap());
        assert_ne!(first.salt, second.salt);
        let nonce = |file: &[u8]| file.get(52..76).unwrap().to_vec();
        let sealed = [first.seal(Zeroizing::new(Vec::new())).unwrap(), first.seal(Zeroizing::new(Vec::new())).unwrap()];
        assert_ne!(nonce(&sealed[0]), nonce(&sealed[1]));
    }

    #[test]
    fn an_empty_plaintext_is_just_the_tag() {
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        let file = protection.seal_with(Zeroizing::new(Vec::new()), &mut Counting(0)).unwrap();
        assert_eq!(file.len(), 19 + 32 + 1 + 24 + 16);
        assert!(open(&file, &passphrase()).unwrap().1.is_empty());
    }

    #[test]
    fn a_file_without_room_for_the_tag_is_not_a_key_file() {
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        let file = protection.seal_with(Zeroizing::new(Vec::new()), &mut Counting(0)).unwrap();
        assert_eq!(open(&file[..file.len() - 1], &passphrase()).map(|_| ()), Err(KeyFileError::NotAKeyFile));
    }

    #[test]
    fn the_largest_salt_is_accepted_and_one_byte_more_is_not() {
        let protection = Protection::derive(&passphrase(), params(), vec![9; 64]).unwrap();
        let file = protection.seal_with(Zeroizing::new(b"x".to_vec()), &mut Counting(0)).unwrap();
        assert!(open(&file, &passphrase()).is_ok());
        let mut longer = file.clone();
        longer[18] = 65;
        assert_eq!(open(&longer, &passphrase()).map(|_| ()), Err(KeyFileError::UnsupportedParameters));
    }

    #[test]
    fn a_file_of_exactly_the_largest_size_is_read() {
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        let plaintext = vec![0; MAX_FILE_LEN - (19 + 32 + 1 + 24 + 16)];
        let file = protection.seal_with(Zeroizing::new(plaintext), &mut Counting(0)).unwrap();
        assert_eq!(file.len(), MAX_FILE_LEN);
        assert!(open(&file, &passphrase()).is_ok());
        let too_much = vec![0; MAX_FILE_LEN];
        assert_eq!(
            protection.seal_with(Zeroizing::new(too_much), &mut Counting(0)).map(|_| ()),
            Err(KeyFileError::TooLarge)
        );
    }

    #[test]
    fn no_entropy_no_salt_and_no_nonce() {
        assert_eq!(
            Protection::salted(&passphrase(), params(), &mut FailingEntropy).map(|_| ()).err(),
            Some(KeyFileError::Entropy)
        );
        let protection = Protection::salted(&passphrase(), params(), &mut Counting(0)).unwrap();
        assert_eq!(
            protection.seal_with(Zeroizing::new(Vec::new()), &mut FailingEntropy).err(),
            Some(KeyFileError::Entropy)
        );
    }
}
