//! CRC-32 (IEEE 802.3, the polynomial of zip and PNG) for the envelope's
//! trailer. A checksum against truncation and accidental damage, not
//! against tampering: persisted values are not authenticated
//! (docs/ARCHITECTURE.md §11).

/// The reflected polynomial 0x04C11DB7.
const POLYNOMIAL: u32 = 0xEDB8_8320;

/// The CRC-32 of `bytes`, bit by bit: persisted values are small and
/// written rarely, so no table is kept.
pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (POLYNOMIAL & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::crc32;

    #[test]
    fn the_check_value_of_the_standard_is_met() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
