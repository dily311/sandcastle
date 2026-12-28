use std::{
    collections::{BTreeSet, HashMap},
    net::IpAddr,
    sync::{Arc, Mutex},
};

use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use chrono::{Datelike, Duration as ChronoDuration, Utc};
use rcgen::{
    CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SanType,
    PKCS_ECDSA_P256_SHA256,
};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    CertificateError, ClientConfig, DigitallySignedStruct, Error as RustlsError, PeerIncompatible,
    ServerConfig, SignatureScheme,
};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::{LinkError, Result};

/// Abstract secret storage contract for device-link keys and tokens.
/// All keys MUST be valid UUID strings (matching `provider-core::SecretStore`).
pub trait LinkSecretStore: Send + Sync {
    fn get(&self, uuid_key: &str) -> Result<Option<String>>;
    fn set(&self, uuid_key: &str, value: Option<&str>) -> Result<()>;
}

/// Validates and canonicalizes a secret store key as a UUID string.
pub fn validate_uuid_key(key: &str) -> Result<String> {
    Uuid::parse_str(key)
        .map(|u| u.to_string())
        .map_err(|_| LinkError::InvalidSecretKey)
}

/// In-memory UUID-enforcing `LinkSecretStore` for tests and ephemeral tooling.
#[derive(Default)]
pub struct InMemoryLinkSecretStore {
    inner: Mutex<HashMap<String, String>>,
}

impl InMemoryLinkSecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl LinkSecretStore for InMemoryLinkSecretStore {
    fn get(&self, uuid_key: &str) -> Result<Option<String>> {
        let key = validate_uuid_key(uuid_key)?;
        let guard = self
            .inner
            .lock()
            .map_err(|_| LinkError::SecretStore("lock poisoned".into()))?;
        Ok(guard.get(&key).cloned())
    }

    fn set(&self, uuid_key: &str, value: Option<&str>) -> Result<()> {
        let key = validate_uuid_key(uuid_key)?;
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| LinkError::SecretStore("lock poisoned".into()))?;
        if let Some(v) = value {
            guard.insert(key, v.to_owned());
        } else {
            guard.remove(&key);
        }
        Ok(())
    }
}

/// Host TLS identity anchored on a single persistent ECDSA P-256 keypair.
/// Re-issuing the X.509 certificate for updated LAN/Tailscale SANs reuses the same
/// private key so `spki_sha256` remains invariant.
pub struct HostTlsIdentity {
    pub key_secret_ref: String,
    pub cert_der: CertificateDer<'static>,
    pub cert_pem: String,
    pkcs8_der: Zeroizing<Vec<u8>>,
    pub spki_sha256: [u8; 32],
}

impl HostTlsIdentity {
    pub fn spki_sha256_hex(&self) -> String {
        encode_spki_hex(&self.spki_sha256)
    }

    pub fn spki_sha256_base64url(&self) -> String {
        encode_spki_base64url(&self.spki_sha256)
    }

    pub fn pkcs8_der(&self) -> &[u8] {
        &self.pkcs8_der
    }

    pub fn server_config(&self) -> Result<Arc<ServerConfig>> {
        build_tls13_server_config(self.cert_der.clone(), &self.pkcs8_der)
    }
}

/// Loads an existing ECDSA P-256 PKCS#8 private key from `store` (if `existing_ref` is provided
/// and present), or generates and persists a new key under a fresh UUID ref.
pub fn load_or_create_host_key(
    store: &dyn LinkSecretStore,
    existing_ref: Option<&str>,
) -> Result<(String, Zeroizing<Vec<u8>>)> {
    if let Some(raw_ref) = existing_ref {
        let key_ref = validate_uuid_key(raw_ref)?;
        if let Some(encoded) = store.get(&key_ref)? {
            let decoded = Zeroizing::new(
                STANDARD
                    .decode(encoded.trim())
                    .map_err(|e| LinkError::Crypto(format!("invalid base64 PKCS#8 key: {e}")))?,
            );
            let pkcs8 = PrivatePkcs8KeyDer::from(decoded.as_slice());
            KeyPair::from_pkcs8_der_and_sign_algo(&pkcs8, &PKCS_ECDSA_P256_SHA256)
                .map_err(|e| LinkError::Crypto(format!("invalid stored P-256 PKCS#8 key: {e}")))?;
            return Ok((key_ref, decoded));
        }
    }

    let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
        .map_err(|e| LinkError::Crypto(format!("failed to generate P-256 keypair: {e}")))?;
    let pkcs8_der = Zeroizing::new(key_pair.serialize_der());
    let encoded = Zeroizing::new(STANDARD.encode(pkcs8_der.as_slice()));
    let key_ref = match existing_ref {
        Some(raw_ref) => validate_uuid_key(raw_ref)?,
        None => Uuid::new_v4().to_string(),
    };
    store.set(&key_ref, Some(&encoded))?;
    Ok((key_ref, pkcs8_der))
}

/// Loads or creates the host private key in `store`, then issues a 5-year self-signed X.509
/// certificate with the requested SANs (IP addresses and DNS hostnames).
pub fn load_or_issue_host_identity(
    store: &dyn LinkSecretStore,
    existing_ref: Option<&str>,
    host_name: &str,
    san_entries: &[String],
) -> Result<HostTlsIdentity> {
    let (key_secret_ref, pkcs8_der) = load_or_create_host_key(store, existing_ref)?;
    issue_certificate_for_key(key_secret_ref, pkcs8_der, host_name, san_entries)
}

/// Re-issues a 5-year self-signed X.509 certificate reusing the given PKCS#8 P-256 private key.
pub fn issue_certificate_for_key(
    key_secret_ref: String,
    pkcs8_der: Zeroizing<Vec<u8>>,
    host_name: &str,
    san_entries: &[String],
) -> Result<HostTlsIdentity> {
    let key_ref = validate_uuid_key(&key_secret_ref)?;
    let pkcs8 = PrivatePkcs8KeyDer::from(pkcs8_der.as_slice());
    let key_pair = KeyPair::from_pkcs8_der_and_sign_algo(&pkcs8, &PKCS_ECDSA_P256_SHA256)
        .map_err(|e| LinkError::Crypto(format!("failed to parse P-256 PKCS#8 key: {e}")))?;

    let mut params = CertificateParams::default();
    let cn = if host_name.trim().is_empty() {
        "Sandcastle Host"
    } else {
        host_name.trim()
    };
    params.distinguished_name.push(DnType::CommonName, cn);
    params.is_ca = IsCa::NoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];

    let now = Utc::now();
    let not_before_date = (now - ChronoDuration::days(1)).date_naive();
    let not_after_date = (now + ChronoDuration::days(365 * 5 + 1)).date_naive();
    params.not_before = rcgen::date_time_ymd(
        not_before_date.year(),
        not_before_date.month() as u8,
        not_before_date.day() as u8,
    );
    params.not_after = rcgen::date_time_ymd(
        not_after_date.year(),
        not_after_date.month() as u8,
        not_after_date.day() as u8,
    );

    let mut seen = BTreeSet::new();
    for entry in san_entries {
        let trimmed = entry.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_owned()) {
            continue;
        }
        if let Ok(ip) = trimmed.parse::<IpAddr>() {
            params.subject_alt_names.push(SanType::IpAddress(ip));
        } else {
            let ia5 = rcgen::Ia5String::try_from(trimmed.to_owned())
                .map_err(|e| LinkError::Certificate(format!("invalid DNS SAN '{trimmed}': {e}")))?;
            params.subject_alt_names.push(SanType::DnsName(ia5));
        }
    }

    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| LinkError::Certificate(format!("failed to self-sign host cert: {e}")))?;
    let cert_der = CertificateDer::from(cert.der().to_vec());
    let cert_pem = cert.pem();
    let spki_sha256 = spki_sha256_from_cert_der(cert_der.as_ref())?;

    Ok(HostTlsIdentity {
        key_secret_ref: key_ref,
        cert_der,
        cert_pem,
        pkcs8_der,
        spki_sha256,
    })
}

/// Extracts the exact DER SubjectPublicKeyInfo bytes from an X.509 certificate and computes SHA-256.
pub fn spki_sha256_from_cert_der(cert_der: &[u8]) -> Result<[u8; 32]> {
    let (_, cert) = x509_parser::parse_x509_certificate(cert_der)
        .map_err(|e| LinkError::Certificate(format!("failed to parse X.509 DER: {e}")))?;
    let spki_raw = cert.public_key().raw;
    let digest = Sha256::digest(spki_raw);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    Ok(out)
}

pub fn encode_spki_hex(hash: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in hash {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn decode_spki_hex(hex: &str) -> Result<[u8; 32]> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 {
        return Err(LinkError::InvalidInput(
            "SPKI SHA-256 hex must be 64 characters".into(),
        ));
    }
    let mut out = [0u8; 32];
    let (chunks, remainder) = trimmed.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(LinkError::InvalidInput(
            "SPKI SHA-256 hex must have even length".into(),
        ));
    }
    for (idx, chunk) in chunks.iter().enumerate() {
        let s = std::str::from_utf8(chunk)
            .map_err(|_| LinkError::InvalidInput("invalid UTF-8 in SPKI hex".into()))?;
        out[idx] = u8::from_str_radix(s, 16)
            .map_err(|_| LinkError::InvalidInput("invalid hex byte in SPKI".into()))?;
    }
    Ok(out)
}

pub fn encode_spki_base64url(hash: &[u8; 32]) -> String {
    URL_SAFE_NO_PAD.encode(hash)
}

pub fn decode_spki_base64url(encoded: &str) -> Result<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .map_err(|e| LinkError::InvalidInput(format!("invalid base64url SPKI: {e}")))?;
    if bytes.len() != 32 {
        return Err(LinkError::InvalidInput(
            "decoded SPKI SHA-256 must be 32 bytes".into(),
        ));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// Returns the explicit `ring`-backed rustls `CryptoProvider`.
/// `aws-lc-rs` is intentionally excluded workspace-wide for Android arm64 and Windows build compatibility.
#[allow(deprecated)]
pub fn ring_crypto_provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Builds a TLS 1.3-only `rustls::ServerConfig` backed explicitly by `ring`.
pub fn build_tls13_server_config(
    cert_der: CertificateDer<'static>,
    pkcs8_der: &[u8],
) -> Result<Arc<ServerConfig>> {
    let provider = ring_crypto_provider();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8_der.to_vec()));
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| LinkError::TlsConfig(format!("failed to enforce TLS 1.3 server: {e}")))?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key)
        .map_err(|e| LinkError::TlsConfig(format!("failed to load server cert/key: {e}")))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

#[derive(Debug)]
struct PinnedSpkiVerifier {
    expected_spki_sha256: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedSpkiVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, RustlsError> {
        let observed = spki_sha256_from_cert_der(end_entity.as_ref())
            .map_err(|_| RustlsError::InvalidCertificate(CertificateError::BadEncoding))?;
        if bool::from(observed.ct_eq(&self.expected_spki_sha256)) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(RustlsError::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        Err(RustlsError::PeerIncompatible(
            PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[derive(Debug)]
struct ProbingSpkiVerifier {
    observed_spki: Arc<Mutex<Option<[u8; 32]>>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for ProbingSpkiVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, RustlsError> {
        let observed = spki_sha256_from_cert_der(end_entity.as_ref())
            .map_err(|_| RustlsError::InvalidCertificate(CertificateError::BadEncoding))?;
        let mut slot = self
            .observed_spki
            .lock()
            .map_err(|_| RustlsError::General("observed_spki mutex poisoned".into()))?;
        *slot = Some(observed);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        Err(RustlsError::PeerIncompatible(
            PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Builds an OWNED TLS 1.3-only `rustls::ClientConfig` pinned to an exact 32-byte SPKI SHA-256.
/// Ignores SAN/hostname while strictly enforcing SPKI match and TLS 1.3 handshake signature verification.
pub fn pinned_client_config(expected_spki_sha256: [u8; 32]) -> Result<ClientConfig> {
    let provider = ring_crypto_provider();
    let verifier = Arc::new(PinnedSpkiVerifier {
        expected_spki_sha256,
        provider: Arc::clone(&provider),
    });
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| LinkError::TlsConfig(format!("failed to enforce TLS 1.3 client: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// Builds an OWNED TLS 1.3-only `rustls::ClientConfig` used exclusively for SPAKE2 Round 1.
/// Records the server's SPKI SHA-256 into `observed_spki` while still verifying the TLS 1.3
/// handshake signature against that certificate's public key.
pub fn probing_client_config(observed_spki: Arc<Mutex<Option<[u8; 32]>>>) -> Result<ClientConfig> {
    let provider = ring_crypto_provider();
    let verifier = Arc::new(ProbingSpkiVerifier {
        observed_spki,
        provider: Arc::clone(&provider),
    });
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| LinkError::TlsConfig(format!("failed to enforce TLS 1.3 probe: {e}")))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// Builds a hardened `reqwest::Client` using an OWNED `rustls::ClientConfig`.
/// Enforces HTTPS-only, no redirects, no automatic retries, and no proxy.
pub fn build_reqwest_client(client_config: ClientConfig) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .use_preconfigured_tls(client_config)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
        .build()
        .map_err(|e| LinkError::HttpClient(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::{TlsAcceptor, TlsConnector};

    #[test]
    fn secret_store_rejects_non_uuid_keys() {
        let store = InMemoryLinkSecretStore::new();
        assert!(matches!(
            store.set("device_link_tls", Some("secret")),
            Err(LinkError::InvalidSecretKey)
        ));
        assert!(matches!(
            store.get("not-a-uuid"),
            Err(LinkError::InvalidSecretKey)
        ));

        let valid = Uuid::new_v4().to_string();
        store.set(&valid, Some("hello")).unwrap();
        assert_eq!(store.get(&valid).unwrap().as_deref(), Some("hello"));
        store.set(&valid, None).unwrap();
        assert!(store.get(&valid).unwrap().is_none());
    }

    #[test]
    fn spki_hex_and_base64url_roundtrip() {
        let store = InMemoryLinkSecretStore::new();
        let id = load_or_issue_host_identity(
            &store,
            None,
            "My PC",
            &["192.168.1.10".into(), "localhost".into()],
        )
        .unwrap();

        let hex = id.spki_sha256_hex();
        assert_eq!(hex.len(), 64);
        assert_eq!(decode_spki_hex(&hex).unwrap(), id.spki_sha256);

        let b64 = id.spki_sha256_base64url();
        assert_eq!(decode_spki_base64url(&b64).unwrap(), id.spki_sha256);
    }

    #[tokio::test]
    async fn reissued_cert_with_new_san_keeps_spki_and_passes_pinned_tls13() {
        let store = InMemoryLinkSecretStore::new();
        let id1 =
            load_or_issue_host_identity(&store, None, "Host-1", &["192.168.0.10".into()]).unwrap();
        let id2 = load_or_issue_host_identity(
            &store,
            Some(&id1.key_secret_ref),
            "Host-1",
            &["100.64.0.42".into(), "10.0.0.5".into()],
        )
        .unwrap();

        assert_eq!(id1.key_secret_ref, id2.key_secret_ref);
        assert_eq!(id1.spki_sha256, id2.spki_sha256);
        assert_ne!(id1.cert_der.as_ref(), id2.cert_der.as_ref());

        // Real TLS 1.3 handshake using id2's server config and pinned client config from id1's SPKI.
        // ServerName intentionally does NOT match SAN to prove SAN is ignored while SPKI + sig are checked.
        let server_cfg = id2.server_config().unwrap();
        let client_cfg = pinned_client_config(id1.spki_sha256).unwrap();

        // Also ensure build_reqwest_client accepts owned ClientConfig cleanly.
        let _http = build_reqwest_client(pinned_client_config(id1.spki_sha256).unwrap()).unwrap();

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();

        let acceptor = TlsAcceptor::from(server_cfg);
        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.unwrap();
            let mut buf = [0u8; 4];
            tls.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"ping");
            tls.write_all(b"pong").await.unwrap();
            tls.shutdown().await.unwrap();
        });

        let connector = TlsConnector::from(Arc::new(client_cfg));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let server_name = ServerName::try_from("unmatched.example.invalid").unwrap();
        let mut tls = connector.connect(server_name, tcp).await.unwrap();
        tls.write_all(b"ping").await.unwrap();
        let mut resp = [0u8; 4];
        tls.read_exact(&mut resp).await.unwrap();
        assert_eq!(&resp, b"pong");

        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn same_public_cert_with_different_private_key_fails_tls13_handshake() {
        let store = InMemoryLinkSecretStore::new();
        let honest =
            load_or_issue_host_identity(&store, None, "Honest", &["127.0.0.1".into()]).unwrap();
        let attacker =
            load_or_issue_host_identity(&store, None, "Attacker", &["127.0.0.1".into()]).unwrap();

        // Build a malicious rustls ServerConfig using a custom ResolvesServerCert that presents
        // honest's public certificate chain but signs the TLS 1.3 CertificateVerify with attacker's
        // private key!
        #[derive(Debug)]
        struct MismatchedKeyResolver {
            certified_key: Arc<rustls::sign::CertifiedKey>,
        }
        impl rustls::server::ResolvesServerCert for MismatchedKeyResolver {
            fn resolve(
                &self,
                _client_hello: rustls::server::ClientHello<'_>,
            ) -> Option<Arc<rustls::sign::CertifiedKey>> {
                Some(Arc::clone(&self.certified_key))
            }
        }

        let provider = ring_crypto_provider();
        let attacker_key =
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(attacker.pkcs8_der().to_vec()));
        let attacker_signing_key = provider
            .key_provider
            .load_private_key(attacker_key)
            .unwrap();
        let mismatched = Arc::new(rustls::sign::CertifiedKey::new(
            vec![honest.cert_der.clone()],
            attacker_signing_key,
        ));

        let bad_server_cfg = Arc::new(
            ServerConfig::builder_with_provider(provider)
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(MismatchedKeyResolver {
                    certified_key: mismatched,
                })),
        );

        // Test BOTH pinned_client_config AND probing_client_config!
        for use_probing in [false, true] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let addr = listener.local_addr().unwrap();
            let acceptor = TlsAcceptor::from(Arc::clone(&bad_server_cfg));

            let server_task = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                let _ = acceptor.accept(tcp).await;
            });

            let client_cfg = if use_probing {
                let slot = Arc::new(Mutex::new(None));
                probing_client_config(slot).unwrap()
            } else {
                pinned_client_config(honest.spki_sha256).unwrap()
            };

            let connector = TlsConnector::from(Arc::new(client_cfg));
            let tcp = TcpStream::connect(addr).await.unwrap();
            let server_name = ServerName::try_from("127.0.0.1").unwrap();
            let res = connector.connect(server_name, tcp).await;
            assert!(
                res.is_err(),
                "mismatched private key MUST fail TLS 1.3 handshake (probing={use_probing})"
            );
            let _ = server_task.await;
        }
    }

    #[tokio::test]
    async fn tls12_client_is_rejected_by_tls13_server() {
        let store = InMemoryLinkSecretStore::new();
        let host =
            load_or_issue_host_identity(&store, None, "TLS13Only", &["127.0.0.1".into()]).unwrap();
        let server_cfg = host.server_config().unwrap();

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let acceptor = TlsAcceptor::from(server_cfg);

        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            acceptor.accept(tcp).await
        });

        // Craft a minimal valid wire-level TLS 1.2 ClientHello (no supported_versions TLS 1.3 ext):
        // Handshake body:
        //   client_version = 0x0303 (TLS 1.2)
        //   random = 32 bytes
        //   session_id_len = 0
        //   cipher_suites = [0xc02f] (TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256), len=2
        //   compression_methods = [0x00], len=1
        //   extensions_len = 0
        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2
        body.extend_from_slice(&[0x11; 32]); // Random
        body.push(0x00); // Session ID length
        body.extend_from_slice(&[0x00, 0x04, 0xc0, 0x2b, 0xc0, 0x2f]); // 2 TLS 1.2 cipher suites
        body.extend_from_slice(&[0x01, 0x00]); // Compression methods: null
        body.extend_from_slice(&[0x00, 0x00]); // No extensions (no supported_versions)

        let body_len = body.len();
        let mut handshake = Vec::with_capacity(4 + body_len);
        handshake.push(0x01); // ClientHello
        handshake.push(((body_len >> 16) & 0xff) as u8);
        handshake.push(((body_len >> 8) & 0xff) as u8);
        handshake.push((body_len & 0xff) as u8);
        handshake.extend_from_slice(&body);

        let hs_len = handshake.len();
        let mut record = Vec::with_capacity(5 + hs_len);
        record.push(0x16); // Handshake record
        record.extend_from_slice(&[0x03, 0x01]); // Legacy record version
        record.push(((hs_len >> 8) & 0xff) as u8);
        record.push((hs_len & 0xff) as u8);
        record.extend_from_slice(&handshake);

        let mut tcp = TcpStream::connect(addr).await.unwrap();
        tcp.write_all(&record).await.unwrap();
        let mut alert_buf = [0u8; 64];
        let n = tcp.read(&mut alert_buf).await.unwrap();
        // Server must respond with a TLS Alert record (content type 0x15) and reject handshake.
        assert!(n >= 7, "expected TLS alert from server, got {n} bytes");
        assert_eq!(alert_buf[0], 0x15, "expected TLS alert content type 0x15");

        let server_res = server_task.await.unwrap();
        assert!(
            server_res.is_err(),
            "TLS 1.3-only server MUST reject TLS 1.2 ClientHello"
        );
    }

    #[tokio::test]
    async fn probing_client_records_observed_spki() {
        let store = InMemoryLinkSecretStore::new();
        let host =
            load_or_issue_host_identity(&store, None, "ProbeHost", &["127.0.0.1".into()]).unwrap();
        let server_cfg = host.server_config().unwrap();

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let acceptor = TlsAcceptor::from(server_cfg);

        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(tcp).await.unwrap();
            let _ = tls.shutdown().await;
        });

        let observed = Arc::new(Mutex::new(None));
        let client_cfg = probing_client_config(Arc::clone(&observed)).unwrap();
        let connector = TlsConnector::from(Arc::new(client_cfg));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let server_name = ServerName::try_from("127.0.0.1").unwrap();
        let mut tls = connector.connect(server_name, tcp).await.unwrap();
        let _ = tls.shutdown().await;
        server_task.await.unwrap();

        assert_eq!(*observed.lock().unwrap(), Some(host.spki_sha256));
    }

    #[tokio::test]
    async fn pinned_client_rejects_mismatched_spki_cert() {
        let store = InMemoryLinkSecretStore::new();
        let host_a =
            load_or_issue_host_identity(&store, None, "HostA", &["127.0.0.1".into()]).unwrap();
        let host_b =
            load_or_issue_host_identity(&store, None, "HostB", &["127.0.0.1".into()]).unwrap();
        assert_ne!(host_a.spki_sha256, host_b.spki_sha256);

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let acceptor = TlsAcceptor::from(host_a.server_config().unwrap());

        let server_task = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let _ = acceptor.accept(tcp).await;
        });

        let client_cfg = pinned_client_config(host_b.spki_sha256).unwrap();
        let connector = TlsConnector::from(Arc::new(client_cfg));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let server_name = ServerName::try_from("127.0.0.1").unwrap();
        assert!(connector.connect(server_name, tcp).await.is_err());
        let _ = server_task.await;
    }
}
