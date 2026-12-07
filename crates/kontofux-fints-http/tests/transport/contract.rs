//! The family's transport contract (`kontofux_fints_testkit::contract`):
//! at most one request, no redirect, `NotSent` only when certain, timeouts
//! and the size bound, against the test kit's TLS server.

use kontofux_fints::limits::Limits;
use kontofux_fints_http::HttpsTransport;
use kontofux_fints_testkit::contract::{Endpoint, transport_contract};

fn transport(endpoint: &Endpoint) -> HttpsTransport {
    let mut limits = Limits::default();
    limits = limits.with_max_message_len(endpoint.max_message_len());
    HttpsTransport::builder(endpoint.url())
        .without_platform_roots()
        .root_certificate(endpoint.root_certificate())
        .timeout(endpoint.timeout())
        .limits(&limits)
        .build()
        .unwrap()
}

#[test]
fn the_https_transport_keeps_the_transport_contract() {
    assert_eq!(transport_contract(transport), Ok(()));
}
