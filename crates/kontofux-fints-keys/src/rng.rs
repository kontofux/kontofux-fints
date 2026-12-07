//! Randomness for RustCrypto from an entropy source: the crate
//! has no random number generator of its own (crate documentation,
//! "Randomness").

use kontofux_fints::env::{Entropy, EntropyError, OsEntropy};
use rsa::rand_core::{TryCryptoRng, TryRng};

/// `N` bytes from `fill`: the words of a generator that fills bytes.
fn filled<const N: usize>(fill: impl FnOnce(&mut [u8]) -> Result<(), EntropyError>) -> Result<[u8; N], EntropyError> {
    let mut bytes = [0; N];
    fill(&mut bytes)?;
    Ok(bytes)
}

/// The caller's [`Entropy`] as a RustCrypto random number generator.
///
/// [`Entropy`] promises cryptographic randomness, so the adapter is a
/// [`TryCryptoRng`]; a failure of the source is passed on, never replaced.
pub(crate) struct EntropyRng<'a>(pub(crate) &'a mut dyn Entropy);

impl TryRng for EntropyRng<'_> {
    type Error = EntropyError;

    fn try_next_u32(&mut self) -> Result<u32, EntropyError> {
        Ok(u32::from_le_bytes(filled(|bytes| self.try_fill_bytes(bytes))?))
    }

    fn try_next_u64(&mut self) -> Result<u64, EntropyError> {
        Ok(u64::from_le_bytes(filled(|bytes| self.try_fill_bytes(bytes))?))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), EntropyError> {
        self.0.fill(dst)
    }
}

impl TryCryptoRng for EntropyRng<'_> {}

/// The randomness of one RSASSA-PSS signature: first the salt, drawn from
/// the caller's entropy before signing, then the operating system's for the
/// blinding of the private-key operation.
///
/// `rsa` draws both from one generator, the salt first (RFC 8017 9.1.1 step
/// 4 precedes the signature primitive). The salt must come from the
/// caller's source, so that a dialog with a deterministic source replays
/// byte for byte; the blinding changes no output and must not consume the
/// caller's bytes. A first request that is not exactly the salt fails
/// closed, and the known-answer test of the signature (salt 32 × `07`)
/// pins the order.
pub(crate) struct SaltThenBlinding {
    salt: Option<[u8; Self::SALT_LEN]>,
}

impl SaltThenBlinding {
    /// The salt length of RAH-10: the length of SHA-256 (HBCI B.1.5).
    pub(crate) const SALT_LEN: usize = 32;

    /// Draws the salt from `entropy`.
    pub(crate) fn new(entropy: &mut dyn Entropy) -> Result<Self, EntropyError> {
        let mut salt = [0; Self::SALT_LEN];
        entropy.fill(&mut salt)?;
        Ok(Self { salt: Some(salt) })
    }
}

impl TryRng for SaltThenBlinding {
    type Error = EntropyError;

    fn try_next_u32(&mut self) -> Result<u32, EntropyError> {
        Ok(u32::from_le_bytes(filled(|bytes| self.try_fill_bytes(bytes))?))
    }

    fn try_next_u64(&mut self) -> Result<u64, EntropyError> {
        Ok(u64::from_le_bytes(filled(|bytes| self.try_fill_bytes(bytes))?))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), EntropyError> {
        match self.salt.take() {
            Some(salt) => {
                let dst: &mut [u8; Self::SALT_LEN] = dst.try_into().map_err(|_| EntropyError)?;
                *dst = salt;
                Ok(())
            }
            None => OsEntropy.fill(dst),
        }
    }
}

impl TryCryptoRng for SaltThenBlinding {}

#[cfg(test)]
mod tests {
    use kontofux_fints_testkit::env::FailingEntropy;

    use super::*;

    struct Constant(u8);

    impl Entropy for Constant {
        fn fill(&mut self, buffer: &mut [u8]) -> Result<(), EntropyError> {
            buffer.fill(self.0);
            Ok(())
        }
    }

    #[test]
    fn the_first_request_gets_the_salt_and_later_ones_the_operating_system() {
        let mut rng = SaltThenBlinding::new(&mut Constant(7)).unwrap();
        let mut salt = [0; 32];
        rng.try_fill_bytes(&mut salt).unwrap();
        assert_eq!(salt, [7; 32]);
        let mut blinding = [7; 64];
        rng.try_fill_bytes(&mut blinding).unwrap();
        assert_ne!(blinding, [7; 64], "not the caller's bytes");
    }

    #[test]
    fn a_first_request_that_is_not_the_salt_fails_closed() {
        let mut rng = SaltThenBlinding::new(&mut Constant(7)).unwrap();
        assert_eq!(rng.try_fill_bytes(&mut [0; 31]), Err(EntropyError));
    }

    #[test]
    fn a_failing_source_fails_the_salt() {
        assert!(SaltThenBlinding::new(&mut FailingEntropy).is_err());
        assert_eq!(EntropyRng(&mut FailingEntropy).try_next_u64(), Err(EntropyError));
    }
}
