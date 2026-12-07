//! The head of an answer: its status line and the header fields that
//! decide how its body is framed (RFC 9112 §4, §5, §6.3).

use std::io::BufRead;

use crate::error::Failure;
use crate::response::line::read_line;

/// What the transport needs of a head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Head {
    pub(crate) status: u16,
    pub(crate) framing: Framing,
}

/// How the end of the body is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    /// `Content-Length`.
    Length(u64),
    /// `Transfer-Encoding: chunked`.
    Chunked,
    /// Neither: the body ends when the server closes the connection.
    Close,
}

const HEAD: &str = "the head of the answer";

/// Reads one head (status line and header fields up to the empty line),
/// taking its length from `budget`.
pub(crate) fn read_head<R: BufRead>(input: &mut R, budget: &mut usize) -> Result<Head, Failure> {
    let status = status_line(&read_line(input, budget, HEAD)?)?;
    let mut framing = FramingFields::default();
    loop {
        let line = read_line(input, budget, HEAD)?;
        if line.is_empty() {
            return Ok(Head { status, framing: framing.framing() });
        }
        let (name, value) = field(&line)?;
        framing.add(name, value)?;
    }
}

/// Reads `HTTP/1.x SP status [SP reason]` and returns the status code.
pub(crate) fn status_line(line: &[u8]) -> Result<u16, Failure> {
    let not_http = || Failure::malformed("the answer does not start with an HTTP/1 status line");
    let rest = line.strip_prefix(b"HTTP/1.").ok_or_else(not_http)?;
    let rest = rest.strip_prefix(b"1 ").or_else(|| rest.strip_prefix(b"0 ")).ok_or_else(not_http)?;
    let (code, reason) = rest.split_at_checked(3).ok_or_else(not_http)?;
    if !code.iter().all(u8::is_ascii_digit) || !(reason.is_empty() || reason.starts_with(b" ")) {
        return Err(not_http());
    }
    let status = std::str::from_utf8(code).ok().and_then(|code| code.parse::<u16>().ok());
    status.filter(|status| (100..=599).contains(status)).ok_or_else(not_http)
}

/// Splits a header (or trailer) field line into name and value, without
/// the optional white space around the value (RFC 9112 §5.1).
///
/// Line folding (a line starting with white space) is refused, as RFC 9112
/// §5.2 allows; so is white space before the colon, which §5.1 requires.
pub(crate) fn field(line: &[u8]) -> Result<(&[u8], &[u8]), Failure> {
    if line.first().is_some_and(|byte| matches!(byte, b' ' | b'\t')) {
        return Err(Failure::malformed("a folded header field"));
    }
    let colon =
        line.iter().position(|&byte| byte == b':').ok_or(Failure::malformed("a header field without a colon"))?;
    let (name, value) = line.split_at_checked(colon).ok_or(Failure::malformed("a header field without a colon"))?;
    if name.is_empty() || !name.iter().all(|&byte| is_token(byte)) {
        return Err(Failure::malformed("an invalid header field name"));
    }
    let value = trim(value.get(1..).unwrap_or_default());
    if !value.iter().all(|&byte| byte == b'\t' || (byte >= b' ' && byte != 0x7F)) {
        return Err(Failure::malformed("a control character in a header field"));
    }
    Ok((name, value))
}

/// `tchar` of RFC 9110 §5.6.2.
fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// `value` without leading and trailing spaces and tabs.
pub(crate) fn trim(value: &[u8]) -> &[u8] {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t');
    let start = value.iter().position(|byte| !is_space(byte)).unwrap_or(value.len());
    let end = value.iter().rposition(|byte| !is_space(byte)).map_or(start, |last| last.saturating_add(1));
    value.get(start..end).unwrap_or_default()
}

/// The framing fields seen so far.
#[derive(Debug, Default)]
struct FramingFields {
    length: Option<u64>,
    chunked: bool,
}

impl FramingFields {
    fn add(&mut self, name: &[u8], value: &[u8]) -> Result<(), Failure> {
        let items = value.split(|&byte| byte == b',').map(trim).filter(|item| !item.is_empty());
        if name.eq_ignore_ascii_case(b"content-length") {
            for item in items {
                self.add_length(content_length(item)?)?;
            }
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            for item in items {
                self.add_coding(item)?;
            }
        }
        Ok(())
    }

    /// Repeated lengths must agree (RFC 9110 §8.6).
    fn add_length(&mut self, length: u64) -> Result<(), Failure> {
        match self.length {
            Some(known) if known != length => Err(Failure::malformed("conflicting Content-Length fields")),
            _ => {
                self.length = Some(length);
                Ok(())
            }
        }
    }

    /// Only `chunked`, once (RFC 9112 §6.1, §7): the request asked for no
    /// compression.
    fn add_coding(&mut self, coding: &[u8]) -> Result<(), Failure> {
        if !coding.eq_ignore_ascii_case(b"chunked") || self.chunked {
            return Err(Failure::malformed("a transfer coding other than chunked"));
        }
        self.chunked = true;
        Ok(())
    }

    /// `Transfer-Encoding` overrides `Content-Length` (RFC 9112 §6.3); the
    /// connection serves one answer only, so the combination cannot smuggle
    /// a second one.
    fn framing(&self) -> Framing {
        match (self.chunked, self.length) {
            (true, _) => Framing::Chunked,
            (false, Some(length)) => Framing::Length(length),
            (false, None) => Framing::Close,
        }
    }
}

/// `1*DIGIT`; a number beyond `u64` is beyond every bound.
fn content_length(digits: &[u8]) -> Result<u64, Failure> {
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(Failure::malformed("an invalid Content-Length"));
    }
    digits.iter().try_fold(0u64, |length, digit| {
        length
            .checked_mul(10)
            .and_then(|length| length.checked_add(u64::from(char::from(*digit).to_digit(10)?)))
            .ok_or(Failure::too_large("the announced body"))
    })
}

#[cfg(test)]
mod tests {
    use kontofux_fints::transport::Kind;

    use super::*;

    fn head(text: &str) -> Result<Head, Kind> {
        read_head(&mut text.as_bytes(), &mut 1024).map_err(|failure| failure.kind())
    }

    #[test]
    fn status_lines_of_http_1_0_and_1_1_are_read() {
        assert_eq!(status_line(b"HTTP/1.1 200 OK").unwrap(), 200);
        assert_eq!(status_line(b"HTTP/1.0 503 Service Unavailable").unwrap(), 503);
        assert_eq!(status_line(b"HTTP/1.1 204").unwrap(), 204);
        assert_eq!(status_line(b"HTTP/1.1 302 ").unwrap(), 302);
    }

    #[test]
    fn anything_else_is_not_a_status_line() {
        for line in ["HTTP/2 200 OK", "HTTP/1.1 20 OK", "HTTP/1.1 2000 OK", "HTTP/1.1 099 Low", "HTTP/1.1 600 High"] {
            assert!(status_line(line.as_bytes()).is_err(), "{line}");
        }
        for line in ["http/1.1 200 OK", "HTTP/1.1  200 OK", "HTTP/1.1 2x0 OK", "HTTP/1.1 200OK", "HNHBK:1:3+"] {
            assert!(status_line(line.as_bytes()).is_err(), "{line}");
        }
    }

    #[test]
    fn a_field_is_split_and_its_value_trimmed() {
        assert_eq!(field(b"Content-Length: \t 42 \t").unwrap(), (b"Content-Length".as_slice(), b"42".as_slice()));
        assert_eq!(field(b"X-Empty:").unwrap(), (b"X-Empty".as_slice(), b"".as_slice()));
    }

    #[test]
    fn folded_and_malformed_fields_are_refused() {
        for line in
            [" continued", "\tcontinued", "Content-Length : 1", ": value", "no colon", "Bad\u{7f}: x", "X: a\u{1}b"]
        {
            let failure = field(line.as_bytes()).unwrap_err();
            assert_eq!(failure.kind(), Kind::Decode, "{line:?}");
        }
    }

    #[test]
    fn the_framing_follows_rfc_9112_section_6_3() {
        assert_eq!(head("HTTP/1.1 200 OK\r\ncontent-length: 7\r\n\r\n").unwrap().framing, Framing::Length(7));
        assert_eq!(head("HTTP/1.1 200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n").unwrap().framing, Framing::Chunked);
        let both = "HTTP/1.1 200 OK\r\nContent-Length: 7\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(head(both).unwrap().framing, Framing::Chunked);
        assert_eq!(head("HTTP/1.0 200 OK\r\nServer: x\r\n\r\n").unwrap().framing, Framing::Close);
    }

    #[test]
    fn repeated_lengths_must_agree() {
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 7, 7\r\nContent-Length: 7\r\n\r\n").unwrap().status, 200);
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 7\r\nContent-Length: 8\r\n\r\n"), Err(Kind::Decode));
    }

    #[test]
    fn invalid_or_overflowing_lengths_are_refused() {
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n"), Err(Kind::Decode));
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 0x10\r\n\r\n"), Err(Kind::Decode));
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 18446744073709551615\r\n\r\n").unwrap().status, 200);
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 18446744073709551616\r\n\r\n"), Err(Kind::TooLarge));
    }

    #[test]
    fn only_chunked_is_accepted_as_transfer_coding_and_only_once() {
        assert_eq!(head("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n"), Err(Kind::Decode));
        assert_eq!(head("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked, chunked\r\n\r\n"), Err(Kind::Decode));
    }

    #[test]
    fn a_head_beyond_its_budget_is_too_large() {
        let text = format!("HTTP/1.1 200 OK\r\nX-Padding: {}\r\n\r\n", "p".repeat(1024));
        assert_eq!(head(&text), Err(Kind::TooLarge));
    }

    #[test]
    fn a_head_cut_short_is_an_io_failure() {
        assert_eq!(head("HTTP/1.1 200 OK\r\nContent-Length: 7\r\n"), Err(Kind::Io));
    }
}
