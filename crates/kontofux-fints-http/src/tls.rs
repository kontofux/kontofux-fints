//! The TLS configuration: rustls with `aws-lc-rs`, TLS 1.2 or 1.3, and a
//! certificate check that cannot be switched off.

use std::sync::Arc;

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::CertificateDer;
use rustls::version::{TLS12, TLS13};
use rustls::{ClientConfig, RootCertStore};

use crate::error::BuildError;

/// The configuration every connection of a transport shares, with its
/// session cache (TLS resumption).
///
/// `roots` are DER-encoded certificates to trust in addition to the
/// platform's trust store, or instead of it when `platform_roots` is false.
pub(crate) fn client_config(roots: &[Vec<u8>], platform_roots: bool) -> Result<Arc<ClientConfig>, BuildError> {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let (store, certificates) = read_roots(roots)?;
    let verifier = if platform_roots {
        platform_verifier(certificates, Arc::clone(&provider))?
    } else {
        pinned_verifier(store, Arc::clone(&provider))?
    };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13, &TLS12])
        .map_err(|error| BuildError::Verifier(Box::new(error)))?
        // A custom verifier is the only way to add roots to the platform
        // verifier; both verifiers check certificates fully.
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    // Says what the client speaks; a server without ALPN ignores it.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Checks each added root and collects them, in a store for pinning and as
/// a list for the platform verifier.
fn read_roots(roots: &[Vec<u8>]) -> Result<(RootCertStore, Vec<CertificateDer<'static>>), BuildError> {
    let mut store = RootCertStore::empty();
    let mut certificates = Vec::with_capacity(roots.len());
    for (index, der) in roots.iter().enumerate() {
        let certificate = CertificateDer::from(der.clone());
        store.add(certificate.clone()).map_err(|_| BuildError::InvalidCertificate { index })?;
        certificates.push(certificate);
    }
    Ok((store, certificates))
}

/// Only the added roots.
fn pinned_verifier(
    store: RootCertStore,
    provider: Arc<CryptoProvider>,
) -> Result<Arc<dyn ServerCertVerifier>, BuildError> {
    if store.is_empty() {
        return Err(BuildError::NoRoots);
    }
    let verifier = WebPkiServerVerifier::builder_with_provider(Arc::new(store), provider)
        .build()
        .map_err(|error| BuildError::Verifier(Box::new(error)))?;
    Ok(verifier)
}

/// The operating system's verifier and trust store, plus the added roots.
#[cfg(not(target_os = "android"))]
fn platform_verifier(
    roots: Vec<CertificateDer<'static>>,
    provider: Arc<CryptoProvider>,
) -> Result<Arc<dyn ServerCertVerifier>, BuildError> {
    let verifier = if roots.is_empty() {
        rustls_platform_verifier::Verifier::new(provider)
    } else {
        rustls_platform_verifier::Verifier::new_with_extra_roots(roots, provider)
    };
    Ok(Arc::new(verifier.map_err(|error| BuildError::Verifier(Box::new(error)))?))
}

/// The operating system's verifier and trust store; Android's cannot take
/// additional roots.
#[cfg(target_os = "android")]
fn platform_verifier(
    roots: Vec<CertificateDer<'static>>,
    provider: Arc<CryptoProvider>,
) -> Result<Arc<dyn ServerCertVerifier>, BuildError> {
    if !roots.is_empty() {
        return Err(BuildError::ExtraRootsUnsupported);
    }
    let verifier = rustls_platform_verifier::Verifier::new(provider);
    Ok(Arc::new(verifier.map_err(|error| BuildError::Verifier(Box::new(error)))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_added_root_is_checked_and_named_by_its_position() {
        let result = client_config(&[b"first".to_vec(), b"second".to_vec()], false);

        assert!(matches!(result, Err(BuildError::InvalidCertificate { index: 0 })), "{result:?}");
    }

    #[test]
    fn pinning_without_roots_trusts_nobody_and_is_refused() {
        assert!(matches!(client_config(&[], false), Err(BuildError::NoRoots)));
    }
}
