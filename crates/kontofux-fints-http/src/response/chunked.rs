//! The chunked transfer coding (RFC 9112 §7.1): chunk sizes, chunk data and
//! the trailer section, all bounded.

use std::io::BufRead;

use crate::MAX_HEAD_LEN;
use crate::error::Failure;
use crate::response::body::append_exactly;
use crate::response::head::{field, trim};
use crate::response::line::{expect_line_end, read_line};

/// The longest chunk-size line, extensions included. Extensions carry
/// nothing the transport uses; a size line near this bound is not a bank's.
const MAX_SIZE_LINE: usize = 1024;

/// Reads a chunked body of at most `max_len` bytes and the trailer section
/// after it, which is checked and dropped.
pub(crate) fn read_chunked<R: BufRead>(input: &mut R, max_len: usize) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    loop {
        let mut budget = MAX_SIZE_LINE;
        let size = chunk_size(&read_line(input, &mut budget, "a chunk-size line")?)?;
        if size == 0 {
            skip_trailers(input)?;
            return Ok(body);
        }
        let size = usize::try_from(size)
            .ok()
            .filter(|size| body.len().checked_add(*size).is_some_and(|total| total <= max_len))
            .ok_or(Failure::too_large("the chunked body"))?;
        append_exactly(input, &mut body, size)?;
        expect_line_end(input)?;
    }
}

/// `1*HEXDIG [ BWS ";" chunk-ext ]`; a size beyond `u64` is beyond every
/// bound.
pub(crate) fn chunk_size(line: &[u8]) -> Result<u64, Failure> {
    let digits = line.iter().take_while(|byte| byte.is_ascii_hexdigit()).count();
    let (hex, rest) = line.split_at_checked(digits).ok_or(Failure::malformed("a malformed chunk size"))?;
    let rest = trim(rest);
    if hex.is_empty() || !(rest.is_empty() || rest.starts_with(b";")) {
        return Err(Failure::malformed("a malformed chunk size"));
    }
    hex.iter().try_fold(0u64, |size, &digit| {
        let value = char::from(digit).to_digit(16).map(u64::from).unwrap_or_default();
        size.checked_mul(16).and_then(|size| size.checked_add(value)).ok_or(Failure::too_large("a chunk"))
    })
}

/// Reads the trailer fields up to the empty line, within the bound of a
/// head; they are checked like header fields and not used.
fn skip_trailers<R: BufRead>(input: &mut R) -> Result<(), Failure> {
    let mut budget = MAX_HEAD_LEN;
    loop {
        let line = read_line(input, &mut budget, "the trailer section")?;
        if line.is_empty() {
            return Ok(());
        }
        field(&line)?;
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::transport::Kind;

    use super::*;

    fn chunked(input: &str, max_len: usize) -> Result<Vec<u8>, Kind> {
        read_chunked(&mut input.as_bytes(), max_len).map_err(|failure| failure.kind())
    }

    #[test]
    fn chunk_sizes_are_hexadecimal_with_optional_extensions() {
        assert_eq!(chunk_size(b"0").unwrap(), 0);
        assert_eq!(chunk_size(b"1aF").unwrap(), 0x1AF);
        assert_eq!(chunk_size(b"10;name=value").unwrap(), 16);
        assert_eq!(chunk_size(b"10 \t;ext").unwrap(), 16);
        assert_eq!(chunk_size(b"10  ").unwrap(), 16);
    }

    #[test]
    fn malformed_chunk_sizes_are_refused() {
        for line in ["", "zz", "0x10", "-1", "+1", " 10", "10 x", "1 0"] {
            assert_eq!(chunk_size(line.as_bytes()).unwrap_err().kind(), Kind::Decode, "{line:?}");
        }
    }

    #[test]
    fn a_chunk_size_beyond_64_bits_is_too_large() {
        assert_eq!(chunk_size(b"ffffffffffffffff").unwrap(), u64::MAX);
        assert_eq!(chunk_size(b"10000000000000000").unwrap_err().kind(), Kind::TooLarge);
    }

    #[test]
    fn chunks_are_joined_and_trailers_dropped() {
        assert_eq!(chunked("3\r\nabc\r\n2;x=y\r\nde\r\n0\r\nX-Trailer: 1\r\n\r\n", 5).unwrap(), b"abcde");
        assert_eq!(chunked("3\nabc\n0\n\n", 3).unwrap(), b"abc");
    }

    #[test]
    fn the_bound_applies_to_the_sum_of_the_chunks() {
        assert_eq!(chunked("3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n", 5), Err(Kind::TooLarge));
        assert_eq!(chunked("ffffffffffffffff\r\n", 5), Err(Kind::TooLarge));
    }

    #[test]
    fn chunk_data_longer_than_its_size_is_malformed() {
        assert_eq!(chunked("3\r\nabcd\r\n0\r\n\r\n", 16), Err(Kind::Decode));
    }

    #[test]
    fn a_folded_trailer_is_refused() {
        assert_eq!(chunked("0\r\nX-Trailer: 1\r\n folded\r\n\r\n", 16), Err(Kind::Decode));
    }

    #[test]
    fn a_body_cut_short_anywhere_is_an_io_failure() {
        for input in ["3\r\nab", "3\r\nabc", "3\r\nabc\r\n", "3\r\nabc\r\n0\r\n", "3"] {
            assert_eq!(chunked(input, 16), Err(Kind::Io), "{input:?}");
        }
    }

    #[test]
    fn an_overlong_size_line_is_too_large() {
        let line = format!("1;{}\r\na\r\n0\r\n\r\n", "x".repeat(MAX_SIZE_LINE));
        assert_eq!(chunked(&line, 16), Err(Kind::TooLarge));
    }
}
