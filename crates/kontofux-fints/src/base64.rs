//! Standard Base64 (RFC 4648, section 4), the library's one codec for it:
//! the filter function `MIM` of the HTTPS carrier (Formals data dictionary)
//! and documents banks send encoded (electronic statements as PDF,
//! Messages C.2.5).
//!
//! A private neutral building block (level 0 of `tests/layering.rs`,
//! ARCHITECTURE §8), so that the transport carrier and the operations share
//! it without one layer reaching into another. Its public
//! face is [`crate::transport::http`]. The decoder is bounded by the
//! caller's maximum and tolerant only where senders are known to vary.

/// Why bytes could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Base64Error {
    /// A character outside the alphabet, data after padding, or a dangling
    /// character.
    Malformed,
    /// More bytes than the caller allows.
    TooLarge,
}

#[allow(clippy::arithmetic_side_effects, reason = "each arm subtracts its lower bound: the result is below 26")]
fn sextet_to_char(sextet: u32) -> u8 {
    // `sextet` is masked to six bits by the caller, so each cast is exact.
    match sextet {
        0..=25 => b'A' + sextet as u8,
        26..=51 => b'a' + (sextet - 26) as u8,
        52..=61 => b'0' + (sextet - 52) as u8,
        62 => b'+',
        _ => b'/',
    }
}

#[allow(clippy::arithmetic_side_effects, reason = "each arm subtracts its lower bound: the result is below 64")]
fn char_to_sextet(character: u8) -> Option<u32> {
    Some(u32::from(match character {
        b'A'..=b'Z' => character - b'A',
        b'a'..=b'z' => character - b'a' + 26,
        b'0'..=b'9' => character - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    }))
}

/// Encodes `message`: standard Base64 with padding, without line breaks.
pub(crate) fn encode(message: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(message.len().div_ceil(3).saturating_mul(4));
    for chunk in message.chunks(3) {
        let mut group = 0u32;
        for index in 0..3 {
            group = group << 8 | chunk.get(index).copied().map_or(0, u32::from);
        }
        body.push(sextet_to_char(group >> 18 & 63));
        body.push(sextet_to_char(group >> 12 & 63));
        body.push(if chunk.len() > 1 { sextet_to_char(group >> 6 & 63) } else { b'=' });
        body.push(if chunk.len() > 2 { sextet_to_char(group & 63) } else { b'=' });
    }
    body
}

/// Decodes `body` into at most `max_len` bytes.
///
/// Tolerant where senders are known to vary: ASCII white space (line
/// breaks) is skipped and padding may be missing. Any other character,
/// data after padding or a dangling character is an error.
#[allow(clippy::arithmetic_side_effects, reason = "`bits` stays below 14: six are added, eight taken at 8 or more")]
pub(crate) fn decode(body: &[u8], max_len: usize) -> Result<Vec<u8>, Base64Error> {
    let malformed = || Base64Error::Malformed;
    let mut message = Vec::with_capacity((body.len() / 4 * 3).min(max_len));
    let mut buffer = 0u32;
    let mut bits = 0u32;
    let mut padded = false;
    for &character in body {
        match character {
            b' ' | b'\t' | b'\r' | b'\n' => continue,
            b'=' => {
                padded = true;
                continue;
            }
            _ if padded => return Err(malformed()),
            _ => {}
        }
        buffer = (buffer << 6 | char_to_sextet(character).ok_or_else(malformed)?) & 0xFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            if message.len() >= max_len {
                return Err(Base64Error::TooLarge);
            }
            // At most eight significant bits remain above `bits`.
            message.push((buffer >> bits & 0xFF) as u8);
        }
    }
    // A single leftover character carries no complete byte; leftover bits
    // of a complete group must be zero.
    if bits == 6 || buffer & ((1 << bits) - 1) != 0 {
        return Err(malformed());
    }
    Ok(message)
}
