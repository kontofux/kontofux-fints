//! The request: one `POST` with the message in Base64 and exactly the
//! documented header fields.

use kontofux_fints::transport::http;
use zeroize::Zeroizing;

use crate::CONTENT_TYPE;
use crate::address::Address;

/// The complete request for `message`, head and body in one buffer that is
/// erased when dropped (the message contains the PIN).
///
/// `user_agent` is checked by the builder: visible ASCII and spaces only.
pub(crate) fn encode(address: &Address, user_agent: &str, message: &[u8]) -> Zeroizing<Vec<u8>> {
    // `encode` allocates exactly the encoded length, so the body is never
    // copied by a reallocation before it is erased.
    let body = Zeroizing::new(http::encode(message));
    let head = format!(
        "POST {target} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {user_agent}\r\nContent-Type: {CONTENT_TYPE}\r\n\
         Content-Length: {length}\r\nConnection: close\r\n\r\n",
        target = address.target,
        host = address.authority,
        length = body.len(),
    );
    let mut request = Zeroizing::new(Vec::with_capacity(head.len().saturating_add(body.len())));
    request.extend_from_slice(head.as_bytes());
    request.extend_from_slice(&body);
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_exactly_head_and_base64_body() {
        let address = Address::parse("https://bank.invalid:8443/pintan?x=1").unwrap();

        let request = encode(&address, "Agent/1", b"foobar");

        let expected = "POST /pintan?x=1 HTTP/1.1\r\nHost: bank.invalid:8443\r\nUser-Agent: Agent/1\r\n\
                        Content-Type: text/plain; charset=US-ASCII\r\nContent-Length: 8\r\nConnection: close\r\n\r\n\
                        Zm9vYmFy";
        assert_eq!(String::from_utf8(request.to_vec()).unwrap(), expected);
    }

    #[test]
    fn an_empty_message_has_an_empty_body() {
        let address = Address::parse("https://bank.invalid").unwrap();

        let request = encode(&address, "Agent/1", b"");

        assert!(request.ends_with(b"Content-Length: 0\r\nConnection: close\r\n\r\n"));
    }
}
