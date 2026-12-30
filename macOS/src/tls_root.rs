//! Mattermost-only trust, isolated from the OS trust store.
//! Issuer DERs from Ri0n/matterleast at 716b564 (certificates/matterleast-ruca-bundle.pem).
//! Verify their fingerprints here and require a chain to the original root.
//! Compare the DER, not the PEM line endings, with the certificate at
//! https://gu-st.ru/content/lending/russian_trusted_root_ca_pem.crt.
use super::*;
const DER: &[u8] = include_bytes!("../assets/russian-trusted-root.der");
const SHA: &str = "d26d2d0231b7c39f92cc738512ba54103519e4405d68b5bd703e9788ca8ecf31";

fn verified(data: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data)) == SHA
}
use hyper_util::client::proxy::matcher::Matcher;
// reqwest's native TLS connector is reused for TLS to an HTTPS proxy.
// Never extend trust to this second TLS peer. A plain CONNECT tunnel
// has just the target TLS handshake. Do not probe a proxy route directly.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Route {
    Direct,
    Tunnel,
    SystemOnly,
}
fn route(matcher: &Matcher, base: &str) -> Route {
    let Ok(dst) = base.parse() else {
        return Route::SystemOnly;
    };
    match matcher.intercept(&dst) {
        None => Route::Direct,
        Some(p) if p.uri().scheme_str() == Some("http") => Route::Tunnel,
        Some(_) => Route::SystemOnly,
    }
}
use rustls::{
    ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use security_framework::{
    certificate::SecCertificate, policy::SecPolicy, secure_transport::SslProtocolSide,
    trust::SecTrust,
};

const ISSUERS: [(&[u8], &str); 2] = [
    (
        include_bytes!("../assets/russian-trusted-sub-2022.der"),
        "bbbde2103e790b999ec62bd03cf625a5a2e7c316e10afe6a490eedead8b3fd9b",
    ),
    (
        include_bytes!("../assets/russian-trusted-sub-2024.der"),
        "2155785036c900dbb5f1bb2a1569c80c55595bd6bf94867a29bbddbc7d88a3f2",
    ),
];
pub(super) fn usable() -> bool {
    use sha2::{Digest, Sha256};
    verified(DER)
        && SecCertificate::from_der(DER).is_ok()
        && ISSUERS.iter().all(|(bytes, sha)| {
            format!("{:x}", Sha256::digest(bytes)) == *sha
                && SecCertificate::from_der(bytes).is_ok()
        })
}
pub(super) type Report = Arc<Mutex<Option<CertificateIssue>>>;
#[derive(Debug)]
struct ScopedVerifier {
    host: ServerName<'static>,
    inner: Arc<WebPkiServerVerifier>,
    report: Report,
}
// URL serialization brackets an IPv6 literal. Both TLS and the resolver
// require the address itself, without a port or the URL delimiters.
fn tls_host(url: &Url) -> Option<&str> {
    let host = url.host_str()?;
    Some(host.strip_prefix('[').and_then(|v| v.strip_suffix(']')).unwrap_or(host))
}

impl ScopedVerifier {
    fn new(base: &str, report: Report) -> Result<Self> {
        if !usable() {
            return Err(Error::Address);
        }
        let url = Url::parse(base).map_err(|_| Error::Address)?;
        let host = ServerName::try_from(tls_host(&url).ok_or(Error::Address)?.to_owned())
            .map_err(|_| Error::Address)?;
        let mut roots = RootCertStore::empty();
        roots.add(DER.into()).map_err(|_| Error::Address)?;
        let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
            .build()
            .map_err(|_| Error::Address)?;
        Ok(Self {
            host,
            inner,
            report,
        })
    }
}
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}
fn complete_chain<'a>(sent: &[CertificateDer<'a>]) -> Vec<CertificateDer<'a>> {
    let mut chain = sent.to_vec();
    for (bytes, _) in ISSUERS {
        if !chain.iter().any(|c| c.as_ref() == bytes) {
            chain.push(bytes.into())
        }
    }
    chain
}
// OSStatus values from Security/SecBase.h. SecureTransport also reports
// errSSLBadCert (-9808) for an untrusted, well-formed Russian CA chain.
// This classification can only trigger a fresh, fully verified handshake.
fn classify(code: i32) -> Option<CertificateIssue> {
    use CertificateIssue::*;
    match code {
        -25318 | -67612 | -67843 | -9807 | -9808 | -9812 | -9813 => Some(Untrusted),
        -67602 | -9843 => Some(Name),
        -67818 | -67819 | -9814 | -9815 => Some(Validity),
        -67654 | -67820 | -67899 | -9827 => Some(Blocked),
        _ => None,
    }
}

pub(super) fn native_issue(err: &reqwest::Error) -> Option<CertificateIssue> {
    use std::error::Error as _;
    let mut cause = err.source();
    while let Some(e) = cause {
        if let Some(native) = e.downcast_ref::<native_tls::Error>() {
            // native-tls hides the OSStatus on macOS and localizes Display.
            // Read only the numeric field of the typed Security.framework error.
            // An unknown format must never authorize a fallback.
            let status = format!("{native:?}");
            let code = status
                .strip_prefix("Error { code: ")?
                .split([',', ' '])
                .next()?
                .parse()
                .ok()?;
            return classify(code);
        }
        if let Some(os) = e.downcast_ref::<security_framework::base::Error>() {
            return classify(os.code());
        }
        cause = e.source();
    }
    None
}

// Recheck the real connection, including system distrust, before adding
// the single scoped anchor. Issuers are only path-building inputs.
fn apple_check(
    host: &ServerName<'_>,
    leaf: &CertificateDer<'_>,
    chain: &[CertificateDer<'_>],
) -> std::result::Result<(), CertificateIssue> {
    use CertificateIssue::*;
    let certs = std::iter::once(leaf)
        .chain(chain.iter())
        .map(|cert| SecCertificate::from_der(cert.as_ref()))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Untrusted)?;
    let policy = SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(&host.to_str()));
    let mut trust = SecTrust::create_with_certificates(&certs, &[policy]).map_err(|_| Untrusted)?;
    match trust.evaluate_with_error() {
        Ok(()) => return Ok(()),
        Err(e) if matches!(e.code(), -25318 | -67612 | -67843) => {}
        Err(e) => return Err(classify(e.code() as i32).unwrap_or(Blocked)),
    }
    trust
        .set_anchor_certificates(&[SecCertificate::from_der(DER).map_err(|_| Untrusted)?])
        .map_err(|_| Untrusted)?;
    trust
        .set_trust_anchor_certificates_only(true)
        .map_err(|_| Untrusted)?;
    trust
        .evaluate_with_error()
        .map_err(|e| classify(e.code() as i32).unwrap_or(Untrusted))
}
impl ServerCertVerifier for ScopedVerifier {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        sent: &[CertificateDer<'_>],
        host: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        use CertificateIssue::*;
        use rustls::{CertificateError as C, Error as E};
        let chain = complete_chain(sent);
        let checked = if &self.host != host {
            Err(E::InvalidCertificate(C::NotValidForName))
        } else {
            self.inner.verify_server_cert(leaf, &chain, host, ocsp, now)
        };
        let proof = checked.inspect_err(|err| {
            let issue = match err {
                E::InvalidCertificate(
                    C::Expired
                    | C::ExpiredContext { .. }
                    | C::NotValidYet
                    | C::NotValidYetContext { .. },
                ) => Validity,
                E::InvalidCertificate(C::NotValidForName | C::NotValidForNameContext { .. }) => {
                    Name
                }
                E::InvalidCertificate(C::Revoked) => Blocked,
                _ => Untrusted,
            };
            *self.report.lock().unwrap() = Some(issue);
        })?;
        apple_check(host, leaf, &chain).map_err(|why| {
            *self.report.lock().unwrap() = Some(why);
            E::InvalidCertificate(C::ApplicationVerificationFailure)
        })?;
        *self.report.lock().unwrap() = None;
        Ok(proof)
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(m, cert, d)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        cert: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(m, cert, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}
fn config(base: &str, report: Report) -> Result<ClientConfig> {
    let verifier = ScopedVerifier::new(base, report)?;
    Ok(ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| Error::Address)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth())
}
pub(super) fn attach(
    b: reqwest::ClientBuilder,
    base: &str,
    report: Report,
) -> Result<reqwest::ClientBuilder> {
    let b = b.no_proxy();
    let matcher = Matcher::from_system();
    let b = match route(&matcher, base) {
        Route::Direct => b,
        Route::Tunnel => {
            let proxy = matcher
                .intercept(&base.parse().map_err(|_| Error::Address)?)
                .ok_or(Error::Address)?;
            let mut p = reqwest::Proxy::https(proxy.uri().to_string())?;
            if let Some(auth) = proxy.basic_auth() {
                p = p.custom_http_auth(auth.clone());
            }
            b.proxy(p)
        }
        Route::SystemOnly => return Err(Error::Address),
    };
    Ok(b.use_preconfigured_tls(config(base, report)?))
}
pub(super) fn same_origin(base: &str, to: &Url) -> bool {
    to.username().is_empty()
        && to.password().is_none()
        && Url::parse(base).is_ok_and(|base| base.origin() == to.origin())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CertificateIssue {
    EmbeddedRoot,
    Untrusted,
    Name,
    Validity,
    Blocked,
}

// With extra trust disabled, diagnose direct connections using TLS only.
// Do not send HTTP, use account credentials or probe around a proxy.
pub(super) async fn diagnose_failure(base: String) -> Option<CertificateIssue> {
    let policy = crate::policy::Policy::read();
    if !base.starts_with("https://")
        || !policy.allows(&base)
        || !policy.embedded_root
        || route(&Matcher::from_system(), &base) != Route::Direct
    {
        return None;
    }
    tokio::time::timeout(
        Duration::from_secs(6),
        tokio::task::spawn_blocking(move || {
            use std::net::{TcpStream, ToSocketAddrs};
            let u = Url::parse(&base).ok()?;
            let host = tls_host(&u)?;
            let timeout = Duration::from_secs(2);
            let report = Report::default();
            let cfg = config(&base, report.clone()).ok()?;
            let mut conn =
                rustls::ClientConnection::new(Arc::new(cfg), host.to_owned().try_into().ok()?)
                    .ok()?;
            let mut stream = (host, u.port_or_known_default()?)
                .to_socket_addrs()
                .ok()?
                .take(4)
                .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())?;
            stream.set_read_timeout(Some(timeout)).ok()?;
            stream.set_write_timeout(Some(timeout)).ok()?;
            if conn.complete_io(&mut stream).is_ok() {
                Some(CertificateIssue::EmbeddedRoot)
            } else {
                *report.lock().unwrap()
            }
        }),
    )
    .await
    .ok()?
    .ok()?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apple_trust_diagnostics() {
        use CertificateIssue::*;
        assert_eq!(classify(-9808), Some(Untrusted));
        assert_eq!(classify(-67843), Some(Untrusted));
        assert_eq!(classify(-67602), Some(Name));
        assert_eq!(classify(-67818), Some(Validity));
        assert_eq!(classify(-67654), Some(Blocked));
        assert_eq!(classify(-67820), Some(Blocked));
        assert_eq!(classify(-9806), None); // TCP closed without a TLS alert
    }
    #[test]
    fn trust_anchor_proxy() {
        let url = "https://chat.test:9443/mattermost";
        assert_eq!(route(&Matcher::builder().build(), url), Route::Direct);
        assert_eq!(
            route(
                &Matcher::builder().https("http://proxy.test:3128").build(),
                url
            ),
            Route::Tunnel
        );
        assert_eq!(
            route(
                &Matcher::builder().https("https://proxy.test:8443").build(),
                url
            ),
            Route::SystemOnly
        );
    }
    #[test]
    fn ipv6_scope_uses_the_ip_without_url_brackets() {
        let v = ScopedVerifier::new("https://[::1]:8443/work", Report::default()).unwrap();
        assert_eq!(v.host, ServerName::try_from("::1").unwrap());
        assert_ne!(v.host, ServerName::try_from("::2").unwrap());
    }
    #[test]
    fn trust_anchor_scope() {
        assert!(verified(DER));
        let mut changed = DER.to_vec();
        changed[42] ^= 1;
        assert!(!verified(&changed));
        let base = "https://chat.test:9443/app";
        assert!(same_origin(
            base,
            &Url::parse("https://chat.test:9443/app/oauth/access_token").unwrap()
        ));
        for s in [
            "https://chat.test",
            "https://chat.test.example:9443",
            "https://user@chat.test:9443",
            "https://github.com",
            "http://chat.test:9443",
        ] {
            assert!(!same_origin(base, &Url::parse(s).unwrap()));
        }
        let old: Session =
            serde_json::from_str(r#"{"base":"https://chat.test","token":"test","user_id":"test"}"#)
                .unwrap();
        assert!(!old.embedded_root);
    }
    #[test]
    fn intermediate_certificates_are_not_trust_anchors() {
        assert!(usable());
        let augmented = complete_chain(&[]);
        assert_eq!(augmented.len(), 2);
        assert_eq!(complete_chain(&augmented), augmented);
        let verifier = ScopedVerifier::new("https://chat.test", Report::default()).unwrap();
        for issuer in &augmented {
            assert!(
                verifier
                    .verify_server_cert(issuer, &[], &verifier.host, &[], UnixTime::now())
                    .is_err()
            );
        }
    }

    #[test]
    #[ignore = "requires a current DER leaf issued by a bundled CA and its DNS name"]
    fn incomplete_server_chain() {
        let leaf =
            CertificateDer::from(std::fs::read(std::env::var("MF_TLS_LEAF").unwrap()).unwrap());
        let dns = std::env::var("MF_TLS_HOST").unwrap();
        let report = Report::default();
        let verifier = ScopedVerifier::new(&format!("https://{dns}"), report.clone()).unwrap();
        let now = UnixTime::now();
        // Without any supplied issuers the stock root-only verifier must fail.
        assert!(matches!(
            verifier
                .inner
                .verify_server_cert(&leaf, &[], &verifier.host, &[], now),
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer
            ))
        ));
        verifier
            .verify_server_cert(&leaf, &[], &verifier.host, &[], now)
            .unwrap();
        assert_eq!(*report.lock().unwrap(), None);
        let wrong = ScopedVerifier::new("https://wrong.invalid", report.clone()).unwrap();
        assert!(
            wrong
                .verify_server_cert(&leaf, &[], &wrong.host, &[], now)
                .is_err()
        );
        assert_eq!(*report.lock().unwrap(), Some(CertificateIssue::Name));
        let future = UnixTime::since_unix_epoch(Duration::from_secs(2_100_000_000));
        assert!(
            verifier
                .verify_server_cert(&leaf, &[], &verifier.host, &[], future)
                .is_err()
        );
        assert_eq!(*report.lock().unwrap(), Some(CertificateIssue::Validity));
        let mut modified = leaf.as_ref().to_vec();
        *modified.last_mut().unwrap() ^= 1;
        assert!(
            verifier
                .verify_server_cert(&modified.into(), &[], &verifier.host, &[], now)
                .is_err()
        );
        assert_eq!(*report.lock().unwrap(), Some(CertificateIssue::Untrusted));
    }
}
