//! Lines of an answer's head and of its chunk framing, each read within a
//! byte budget.

use std::io::BufRead;

use kontofux_fints::transport::Kind;

use crate::error::Failure;

/// Reads one line and returns it without its end, taking its length
/// (including the end) from `budget`.
///
/// A line ends with CRLF, or with a bare LF, which RFC 9112 §2.2 allows a
/// recipient to accept. A CR anywhere else is refused. `what` names the
/// bounded part in the failure when the budget runs out.
pub(crate) fn read_line<R: BufRead>(input: &mut R, budget: &mut usize, what: &'static str) -> Result<Vec<u8>, Failure> {
    let mut line = Vec::new();
    loop {
        let available = input.fill_buf().map_err(Failure::io)?;
        if available.is_empty() {
            return Err(Failure::closed());
        }
        let (take, complete) = match available.iter().position(|&byte| byte == b'\n') {
            Some(end) => (end.saturating_add(1), true),
            None => (available.len(), false),
        };
        *budget = budget.checked_sub(take).ok_or_else(|| Failure::too_large(what))?;
        line.extend_from_slice(available.get(..take).unwrap_or_default());
        input.consume(take);
        if complete {
            return end_of_line(line);
        }
    }
}

fn end_of_line(mut line: Vec<u8>) -> Result<Vec<u8>, Failure> {
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.contains(&b'\r') {
        return Err(Failure::malformed("a line contains a bare carriage return"));
    }
    Ok(line)
}

/// Reads the end of a line that must follow directly (after chunk data).
pub(crate) fn expect_line_end<R: BufRead>(input: &mut R) -> Result<(), Failure> {
    let mut budget = 2;
    let line = read_line(input, &mut budget, "the end of a chunk").map_err(|failure| match failure.kind() {
        Kind::TooLarge => Failure::malformed("chunk data is not followed by a line end"),
        _ => failure,
    })?;
    if line.is_empty() { Ok(()) } else { Err(Failure::malformed("chunk data is not followed by a line end")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(mut input: &[u8], mut budget: usize) -> Result<Vec<Vec<u8>>, Kind> {
        let mut lines = Vec::new();
        while !input.is_empty() {
            lines.push(read_line(&mut input, &mut budget, "test").map_err(|failure| failure.kind())?);
        }
        Ok(lines)
    }

    #[test]
    fn lines_end_with_crlf_or_a_bare_lf() {
        assert_eq!(lines(b"one\r\ntwo\n\r\n", 64).unwrap(), [b"one".to_vec(), b"two".to_vec(), Vec::new()]);
    }

    #[test]
    fn a_bare_carriage_return_is_malformed() {
        assert_eq!(lines(b"one\rtwo\r\n", 64), Err(Kind::Decode));
    }

    #[test]
    fn the_budget_counts_line_ends_and_spans_lines() {
        assert!(lines(b"abc\r\nde\r\n", 9).is_ok());
        assert_eq!(lines(b"abc\r\nde\r\n", 8), Err(Kind::TooLarge));
    }

    #[test]
    fn a_line_without_an_end_is_cut_short() {
        assert_eq!(lines(b"abc", 64), Err(Kind::Io));
    }

    #[test]
    fn chunk_data_must_be_followed_by_a_line_end() {
        assert!(expect_line_end(&mut b"\r\nrest".as_slice()).is_ok());
        assert!(expect_line_end(&mut b"\nrest".as_slice()).is_ok());
        assert_eq!(expect_line_end(&mut b"xy\r\n".as_slice()).unwrap_err().kind(), Kind::Decode);
        assert_eq!(expect_line_end(&mut b"x\r\n".as_slice()).unwrap_err().kind(), Kind::Decode);
        assert_eq!(expect_line_end(&mut b"\r".as_slice()).unwrap_err().kind(), Kind::Io);
    }
}
