//! Answers as a bank's web server writes them, byte for byte.

use kontofux_fints::transport::http::encode;

/// A message as a bank sends one, with a binary element: what an answer
/// carries. Synthetic; the bytes 0x00 and 0xFF test that nothing but Base64
/// is in the body.
pub fn bank_message() -> Vec<u8> {
    let mut message = b"HNHBK:1:3+000000000123+300+DIALOG-1+1'HIRMG:2:2+0010::Nachricht entgegengenommen.'".to_vec();
    message.extend_from_slice(b"HIBIN:3:1+@4@");
    message.extend_from_slice(&[0x00, 0xFF, 0x40, 0x27]);
    message.extend_from_slice(b"'HNHBS:4:1+1'");
    message
}

/// A message as a client sends one, long enough that a Base64 encoder that
/// breaks lines (every 76 characters) would have to break it, and with the
/// marker `PIN12345` where the PIN would be.
pub fn client_message() -> Vec<u8> {
    let mut message = b"HNHBK:1:3+000000000300+300+0+1'HNSHA:2:2+1++PIN12345'".to_vec();
    message.extend((0..=255u8).cycle().take(300));
    message.extend_from_slice(b"'HNHBS:3:1+1'");
    message
}

/// The Base64 form of `message`, as the transport sends it.
pub fn base64(message: &[u8]) -> Vec<u8> {
    encode(message)
}

/// The Base64 form of `message` with a CRLF after every 76 characters, as
/// some banks send it.
pub fn base64_with_line_breaks(message: &[u8]) -> Vec<u8> {
    let encoded = encode(message);
    let mut wrapped = Vec::new();
    for line in encoded.chunks(76) {
        wrapped.extend_from_slice(line);
        wrapped.extend_from_slice(b"\r\n");
    }
    wrapped
}

/// A response with `status`, the given extra header lines and `body`, with
/// a `Content-Length`.
pub fn response(status: u16, reason: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut response = format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\n", body.len()).into_bytes();
    for header in headers {
        response.extend_from_slice(header.as_bytes());
        response.extend_from_slice(b"\r\n");
    }
    response.extend_from_slice(b"\r\n");
    response.extend_from_slice(body);
    response
}

/// `200 OK` with `message` in Base64 and a `Content-Length`.
pub fn ok(message: &[u8]) -> Vec<u8> {
    response(200, "OK", &["Content-Type: text/plain"], &base64(message))
}

/// `200 OK` with `body` in chunks of `size` bytes and a trailer field.
pub fn chunked(body: &[u8], size: usize) -> Vec<u8> {
    let mut response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for chunk in body.chunks(size) {
        response.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
        response.extend_from_slice(chunk);
        response.extend_from_slice(b"\r\n");
    }
    response.extend_from_slice(b"0\r\nX-Trailer: end\r\n\r\n");
    response
}

/// `200 OK` without a length: the body ends when the connection closes.
pub fn close_delimited(body: &[u8]) -> Vec<u8> {
    let mut response = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
    response.extend_from_slice(body);
    response
}

/// Whether `needle` occurs in `haystack`.
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}
