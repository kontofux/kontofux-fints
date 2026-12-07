//! The body of an answer, by its framing, bounded while it is read.

use std::io::BufRead;

use crate::error::Failure;
use crate::response::chunked::read_chunked;
use crate::response::head::Framing;

/// Reads the body framed as `framing`, at most `max_len` bytes.
///
/// An announced length beyond the bound is refused before anything of the
/// body is read. A body ended by closing must end with TLS' `close_notify`:
/// a connection that just breaks off may have cut the body short, and
/// rustls reports it as an error. A body with a length or in chunks is
/// never read past its end, so a connection closed without `close_notify`
/// after it does not matter (some banks do that).
pub(crate) fn read_body<R: BufRead>(input: &mut R, framing: Framing, max_len: usize) -> Result<Vec<u8>, Failure> {
    match framing {
        Framing::Length(length) => {
            let length = usize::try_from(length)
                .ok()
                .filter(|length| *length <= max_len)
                .ok_or(Failure::too_large("the announced body"))?;
            let mut body = Vec::new();
            append_exactly(input, &mut body, length)?;
            Ok(body)
        }
        Framing::Chunked => read_chunked(input, max_len),
        Framing::Close => read_to_close(input, max_len),
    }
}

/// Appends exactly `length` bytes of `input` to `body`.
pub(crate) fn append_exactly<R: BufRead>(input: &mut R, body: &mut Vec<u8>, length: usize) -> Result<(), Failure> {
    let mut missing = length;
    while missing > 0 {
        let available = input.fill_buf().map_err(Failure::io)?;
        if available.is_empty() {
            return Err(Failure::closed());
        }
        let take = available.len().min(missing);
        body.extend_from_slice(available.get(..take).unwrap_or_default());
        input.consume(take);
        missing = missing.saturating_sub(take);
    }
    Ok(())
}

fn read_to_close<R: BufRead>(input: &mut R, max_len: usize) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    loop {
        let available = input.fill_buf().map_err(Failure::io)?;
        if available.is_empty() {
            return Ok(body);
        }
        if body.len().saturating_add(available.len()) > max_len {
            return Err(Failure::too_large("the body"));
        }
        body.extend_from_slice(available);
        let read = available.len();
        input.consume(read);
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::transport::Kind;

    use super::*;

    fn body(input: &[u8], framing: Framing, max_len: usize) -> Result<Vec<u8>, Kind> {
        read_body(&mut &input[..], framing, max_len).map_err(|failure| failure.kind())
    }

    #[test]
    fn a_length_reads_exactly_that_many_bytes() {
        assert_eq!(body(b"abcdef", Framing::Length(4), 4).unwrap(), b"abcd");
        assert_eq!(body(b"", Framing::Length(0), 0).unwrap(), b"");
    }

    #[test]
    fn a_length_beyond_the_bound_is_refused_before_reading() {
        assert_eq!(body(b"", Framing::Length(5), 4), Err(Kind::TooLarge));
    }

    #[test]
    fn a_body_shorter_than_its_length_is_cut_short() {
        assert_eq!(body(b"abc", Framing::Length(4), 4), Err(Kind::Io));
    }

    #[test]
    fn a_body_ended_by_closing_is_bounded() {
        assert_eq!(body(b"abcd", Framing::Close, 4).unwrap(), b"abcd");
        assert_eq!(body(b"abcde", Framing::Close, 4), Err(Kind::TooLarge));
    }
}
