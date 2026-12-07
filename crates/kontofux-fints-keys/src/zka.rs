//! The data of a RAH-10 message (HBCI B.2.2.1, Abbildung 1): AES-256 in CBC
//! mode with the initialisation vector 0, after the ZKA padding.

use aes::Aes256;
use aes::cipher::array::Array;
use aes::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use kontofux_fints::rah::{CryptoError, SessionKey};
use subtle::{Choice, ConditionallySelectable, ConstantTimeEq};
use zeroize::Zeroizing;

/// The AES block length.
const BLOCK: usize = 16;
/// The first byte of the ZKA padding; the rest are zero bytes.
const MARKER: u8 = 0x80;
/// The initialisation vector of RAH-10: zero ("IVC", HBCI D "Wert des
/// Algorithmusparameters, IV": no value allowed).
const IV: [u8; BLOCK] = [0; BLOCK];

/// Pads `plaintext` (`80`, then `00` up to a multiple of 16 bytes; always
/// at least the `80`) and encrypts it.
pub(crate) fn encrypt(session_key: &SessionKey, plaintext: &[u8]) -> Vec<u8> {
    let mut buffer = Vec::with_capacity((plaintext.len() / BLOCK).saturating_add(1).saturating_mul(BLOCK));
    buffer.extend_from_slice(plaintext);
    buffer.push(MARKER);
    buffer.resize(buffer.len().next_multiple_of(BLOCK), 0);
    let (blocks, rest) = Array::slice_as_chunks_mut(&mut buffer);
    debug_assert!(rest.is_empty(), "padded to whole blocks");
    cbc::Encryptor::<Aes256>::new(session_key.as_bytes().into(), &IV.into()).encrypt_blocks(blocks);
    buffer
}

/// Decrypts `ciphertext` and removes the ZKA padding. Fails with
/// [`CryptoError::Failed`] alone on a length that is not a positive
/// multiple of 16 or a padding that is not the ZKA padding (HBCI B.2.2:
/// "außer dem negativen Prüfergebnis selbst keine weiteren Details").
pub(crate) fn decrypt(session_key: &SessionKey, ciphertext: &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(BLOCK) {
        return Err(CryptoError::Failed);
    }
    let mut buffer = Zeroizing::new(ciphertext.to_vec());
    let (blocks, _) = Array::slice_as_chunks_mut(buffer.as_mut_slice());
    cbc::Decryptor::<Aes256>::new(session_key.as_bytes().into(), &IV.into()).decrypt_blocks(blocks);
    let length = unpadded_length(&buffer).ok_or(CryptoError::Failed)?;
    buffer.truncate(length);
    Ok(buffer)
}

/// The length of the data before the ZKA padding of `padded` (whole blocks,
/// at least one), or `None` if the last block does not end in the padding.
///
/// Runs in constant time over the last block: it looks at every byte, and
/// which byte is the marker decides no branch, so the time does not tell a
/// padding oracle where the padding failed. Only the final yes or no is
/// branched on, and that is the answer anyway.
fn unpadded_length(padded: &[u8]) -> Option<usize> {
    let last: &[u8; BLOCK] = padded.last_chunk()?;
    let mut found = Choice::from(0);
    let mut valid = Choice::from(1);
    let mut padding = 0u8;
    // `length`: the length of the padding if this byte is its marker.
    for (length, byte) in (1u8..).zip(last.iter().rev()) {
        let is_marker = byte.ct_eq(&MARKER);
        // Until the marker is found, scanning from the end, only zero bytes
        // and the marker itself are allowed.
        valid &= found | byte.ct_eq(&0) | is_marker;
        let here = !found & is_marker;
        padding.conditional_assign(&length, here);
        found |= here;
    }
    let valid = valid & found;
    // The padding is found inside `padded`, so it is never longer.
    bool::from(valid).then(|| padded.len().saturating_sub(usize::from(padding)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(bytes: &[u8]) -> Vec<u8> {
        let mut block = bytes.to_vec();
        block.resize(BLOCK, 0);
        block
    }

    #[test]
    fn a_marker_in_the_last_byte_pads_one_byte() {
        let padded = [[0x41; 15].as_slice(), &[MARKER]].concat();
        assert_eq!(unpadded_length(&padded), Some(15));
    }

    #[test]
    fn a_marker_in_the_first_byte_pads_a_whole_block() {
        let padded = [vec![0x41; 16], block(&[MARKER])].concat();
        assert_eq!(unpadded_length(&padded), Some(16));
    }

    #[test]
    fn the_marker_is_the_last_non_zero_byte_even_after_data_bytes_80() {
        // Data that ends in `80 00` followed by the padding `80 00 …`.
        let padded = block(&[0x41, MARKER, 0, MARKER]);
        assert_eq!(unpadded_length(&padded), Some(3));
    }

    #[test]
    fn a_block_without_marker_is_not_padded() {
        assert_eq!(unpadded_length(&[0; 16]), None);
    }

    #[test]
    fn a_non_zero_byte_after_the_marker_is_not_padding() {
        let mut padded = block(&[0x41, MARKER]);
        padded[15] = 0x01;
        assert_eq!(unpadded_length(&padded), None);
    }

    #[test]
    fn another_byte_than_the_marker_closing_the_data_is_not_padding() {
        assert_eq!(unpadded_length(&block(&[0x41, 0x81])), None);
    }

    #[test]
    fn less_than_a_block_has_no_padding() {
        assert_eq!(unpadded_length(&[MARKER; 15]), None);
    }

    #[test]
    fn decryption_refuses_partial_blocks_and_nothing() {
        let key = SessionKey::from_bytes([1; 32]);
        assert_eq!(decrypt(&key, &[0; 17]).map(|_| ()), Err(CryptoError::Failed));
        assert_eq!(decrypt(&key, &[]).map(|_| ()), Err(CryptoError::Failed));
    }
}
