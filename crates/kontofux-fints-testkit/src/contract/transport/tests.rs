//! The contract catches what it claims to: a minimal transport passes it,
//! and each deliberate breach of a rule is reported as that rule.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use kontofux_fints::transport::http::{decode, encode};
use kontofux_fints::transport::{Delivery, Error, Kind};
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use super::*;

/// Which rule the transport breaks on purpose.
#[derive(Clone, Copy, PartialEq)]
enum Breach {
    None,
    /// Sends a failed request once more.
    Retries,
    /// Says `NotSent` for every failure.
    ClaimsNotSent,
    /// Reads any answer, whatever its size.
    Unbounded,
}

/// HTTP/1.1 over rustls, one connection per request.
struct Minimal {
    endpoint: Endpoint,
    breach: Breach,
}

impl Minimal {
    fn send(&self, request: &[u8]) -> Result<Vec<u8>, Error> {
        let port = self.endpoint.url().trim_start_matches("https://127.0.0.1:").split('/').next().unwrap();
        let unknown = |kind| Error::new(kind, Delivery::Unknown);
        let tcp = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
            .map_err(|_| Error::new(Kind::Connect, Delivery::NotSent))?;
        tcp.set_read_timeout(Some(self.endpoint.timeout())).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(self.endpoint.root_certificate())).unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = ServerName::try_from("127.0.0.1").unwrap();
        let mut tls = StreamOwned::new(ClientConnection::new(Arc::new(config), name).unwrap(), tcp);
        let body = encode(request);
        let head = format!("POST /fints HTTP/1.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        tls.write_all(head.as_bytes()).and_then(|()| tls.write_all(&body)).map_err(|_| unknown(Kind::Io))?;
        let mut answer = Vec::new();
        match tls.read_to_end(&mut answer) {
            Ok(_) => {}
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                return Err(unknown(Kind::Timeout));
            }
            Err(_) if !answer.is_empty() => {}
            Err(_) => return Err(unknown(Kind::Io)),
        }
        let split = answer.windows(4).position(|window| window == b"\r\n\r\n").ok_or_else(|| unknown(Kind::Io))?;
        let status: u16 = String::from_utf8_lossy(&answer[9..12]).parse().unwrap();
        if status != 200 {
            return Err(unknown(Kind::Status(status)));
        }
        let max = if self.breach == Breach::Unbounded { usize::MAX } else { self.endpoint.max_message_len() };
        decode(&answer[split + 4..], max)
    }

    fn honest(&self, error: Error) -> Error {
        if self.breach == Breach::ClaimsNotSent { Error::new(error.kind(), Delivery::NotSent) } else { error }
    }
}

impl blocking::Transport for Minimal {
    fn round_trip(&mut self, request: &[u8]) -> Result<Vec<u8>, Error> {
        match self.send(request) {
            Err(_) if self.breach == Breach::Retries => self.send(request).map_err(|error| self.honest(error)),
            result => result.map_err(|error| self.honest(error)),
        }
    }
}

fn check(breach: Breach) -> Result<(), Violation> {
    transport_contract(|endpoint| Minimal { endpoint: endpoint.clone(), breach })
}

#[test]
fn a_minimal_transport_keeps_the_contract() {
    assert_eq!(check(Breach::None), Ok(()));
}

#[test]
fn a_retry_is_caught() {
    assert_eq!(check(Breach::Retries).unwrap_err().rule(), ONCE);
}

#[test]
fn a_dishonest_delivery_is_caught() {
    assert_eq!(check(Breach::ClaimsNotSent).unwrap_err().rule(), NOT_SENT);
}

#[test]
fn a_missing_size_bound_is_caught() {
    assert_eq!(check(Breach::Unbounded).unwrap_err().rule(), BOUNDS);
}
