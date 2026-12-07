//! Certificates made up for each test: a root of its own and a server
//! certificate signed by it. Nothing is read from or written to disk.

use std::sync::Arc;

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use rustls::ServerConfig;
use rustls::crypto::aws_lc_rs::default_provider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::version::{TLS12, TLS13};

/// A certificate authority of the test.
pub struct Authority {
    root: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

impl Authority {
    /// A new root, unknown to every trust store.
    pub fn new(name: &str) -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, name);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let key = KeyPair::generate().unwrap();
        let root = params.self_signed(&key).unwrap().der().clone();
        Self { root, issuer: Issuer::new(params, key) }
    }

    /// The root certificate, DER-encoded, as `Builder::root_certificate`
    /// takes it.
    pub fn root(&self) -> Vec<u8> {
        self.root.to_vec()
    }

    /// A server configuration with a certificate for `names` (host names or
    /// IP addresses) signed by this authority, offering TLS 1.2 and 1.3.
    pub fn server(&self, names: &[&str]) -> Arc<ServerConfig> {
        self.server_with_versions(names, &[&TLS13, &TLS12])
    }

    /// As [`Self::server`], offering only `versions`.
    pub fn server_with_versions(
        &self,
        names: &[&str],
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Arc<ServerConfig> {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new(names).unwrap().signed_by(&key, &self.issuer).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.der().clone(), self.root.clone()], key)
            .unwrap();
        Arc::new(config)
    }
}

/// The address the test servers listen on, as a certificate names it.
pub const LOCAL: &str = "127.0.0.1";
