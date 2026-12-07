//! Reading the answer: heads until the final one, then its body, all within
//! their bounds and before anything is decoded.

mod body;
mod chunked;
mod head;
mod line;

use std::io::BufRead;

use crate::MAX_HEAD_LEN;
use crate::error::Failure;
use crate::response::body::read_body;
use crate::response::head::read_head;

/// The largest body that can carry a message of `max_message_len` bytes:
/// its Base64 form (four thirds), plus one sixteenth of that and a final
/// CRLF for the line breaks some banks add.
pub(crate) fn max_body_len(max_message_len: usize) -> usize {
    let encoded = max_message_len.div_ceil(3).saturating_mul(4);
    encoded.saturating_add(encoded.div_ceil(16)).saturating_add(2)
}

/// Reads the answer and returns the body of a final `2xx` answer, at most
/// `max_body_len` bytes.
///
/// Informational answers (`1xx`) are skipped; their heads count towards
/// [`MAX_HEAD_LEN`] with the final one. Any other status fails as
/// [`kontofux_fints::transport::Kind::Status`] without reading the body:
/// a redirect is not followed and an error page goes nowhere.
pub(crate) fn read_answer<R: BufRead>(input: &mut R, max_body_len: usize) -> Result<Vec<u8>, Failure> {
    let mut budget = MAX_HEAD_LEN;
    let head = loop {
        let head = read_head(input, &mut budget)?;
        match head.status {
            101 => return Err(Failure::malformed("an unrequested protocol switch")),
            100..=199 => continue,
            _ => break head,
        }
    };
    match head.status {
        // No content by definition (RFC 9110 §15.3.5), whatever the fields say.
        204 => Ok(Vec::new()),
        200..=299 => read_body(input, head.framing, max_body_len),
        status => Err(Failure::status(status)),
    }
}

#[cfg(test)]
mod tests {
    use kontofux_fints::transport::Kind;

    use super::*;

    fn answer(input: &str, max_body_len: usize) -> Result<Vec<u8>, Kind> {
        read_answer(&mut input.as_bytes(), max_body_len).map_err(|failure| failure.kind())
    }

    #[test]
    fn the_body_bound_holds_a_message_at_its_bound_with_line_breaks() {
        assert_eq!(max_body_len(0), 2);
        assert_eq!(max_body_len(3), 4 + 1 + 2);
        assert_eq!(max_body_len(3000), 4000 + 250 + 2);
        // 76 characters per line and CRLF: 2 in 78 bytes, less than one in 16.
        let lines = 4000usize.div_ceil(76);
        assert!(4000 + 2 * lines <= max_body_len(3000));
    }

    #[test]
    fn the_body_bound_saturates_instead_of_overflowing() {
        assert_eq!(max_body_len(usize::MAX), usize::MAX);
    }

    #[test]
    fn informational_answers_are_skipped() {
        let input = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 102 Processing\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nab";
        assert_eq!(answer(input, 2).unwrap(), b"ab");
    }

    #[test]
    fn a_protocol_switch_is_malformed() {
        assert_eq!(answer("HTTP/1.1 101 Switching Protocols\r\nUpgrade: h2c\r\n\r\n", 2), Err(Kind::Decode));
    }

    #[test]
    fn informational_heads_count_towards_the_head_bound() {
        let informational = "HTTP/1.1 100 Continue\r\n\r\n".repeat(MAX_HEAD_LEN / 25 + 1);
        assert_eq!(answer(&format!("{informational}HTTP/1.1 200 OK\r\n\r\n"), 2), Err(Kind::TooLarge));
    }

    #[test]
    fn a_final_status_other_than_2xx_is_reported_without_its_body() {
        assert_eq!(
            answer("HTTP/1.1 302 Found\r\nLocation: https://elsewhere.invalid/\r\n\r\n", 2),
            Err(Kind::Status(302))
        );
        assert_eq!(answer("HTTP/1.1 500 Error\r\nContent-Length: 99999\r\n\r\n", 2), Err(Kind::Status(500)));
    }

    #[test]
    fn no_content_has_no_body() {
        assert_eq!(answer("HTTP/1.1 204 No Content\r\nContent-Length: 5\r\n\r\n", 2).unwrap(), b"");
    }
}
