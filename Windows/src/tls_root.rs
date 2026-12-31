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
#[cfg(windows)]
fn contains(store: &str, cert: &[u8]) -> std::io::Result<bool> {
    let mut builder = schannel::cert_store::CertStoreBuilder::new();
    builder.read_only();
    for result in [
        builder.open_current_user(store),
        builder.open_local_machine(store),
    ] {
        match result {
            Ok(s) => {
                if s.certs().any(|c| c.to_der() == cert) {
                    return Ok(true);
                }
            }
            Err(e) if matches!(e.raw_os_error(), Some(2 | 3)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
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
        && ISSUERS
            .iter()
            .all(|(bytes, sha)| format!("{:x}", Sha256::digest(bytes)) == *sha)
}
fn allowed() -> bool {
    usable()
        && !contains("Disallowed", DER).unwrap_or(true)
        && ISSUERS
            .iter()
            .all(|(cert, _)| !contains("Disallowed", cert).unwrap_or(true))
}
pub(super) type Report = Arc<Mutex<Option<CertificateIssue>>>;
#[derive(Debug)]
struct ScopedVerifier {
    host: ServerName<'static>,
    inner: Arc<WebPkiServerVerifier>,
    windows: rustls_platform_verifier::Verifier,
    report: Report,
}
impl ScopedVerifier {
    fn new(base: &str, report: Report, root: &'static [u8]) -> Result<Self> {
        if !allowed() {
            return Err(Error::Address);
        }
        let url = Url::parse(base).map_err(|_| Error::Address)?;
        if url.scheme() != "https" {
            return Err(Error::Address);
        }
        let host = ServerName::try_from(url.host_str().ok_or(Error::Address)?.trim_start_matches('[').trim_end_matches(']').to_owned())
            .map_err(|_| Error::Address)?;
        let mut roots = RootCertStore::empty();
        roots.add(root.into()).map_err(|_| Error::Address)?;
        let inner = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
            .build()
            .map_err(|_| Error::Address)?;
        // Installed roots retain their Windows trust restrictions. Otherwise
        // only the pinned root is added to an in-memory Windows chain engine.
        let windows = if contains("ROOT", root).map_err(|_| Error::Address)? {
            rustls_platform_verifier::Verifier::new(provider())
        } else {
            rustls_platform_verifier::Verifier::new_with_extra_roots([root.into()], provider())
        }
        .map_err(|_| Error::Address)?;
        Ok(Self {
            windows,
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
            self.inner
                .verify_server_cert(leaf, &chain, host, ocsp, now)
                .and_then(|_| {
                    self.windows
                        .verify_server_cert(leaf, &chain, host, ocsp, now)
                })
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
    let verifier = ScopedVerifier::new(base, report, DER)?;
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

// Schannel wraps the original Windows status in an opaque native-tls error.
// Classification is for feedback and suppressing retries only, never for trust.
pub(super) fn native_issue(err: &reqwest::Error) -> Option<CertificateIssue> {
    use std::error::Error as _;
    let mut cause = err.source();
    while let Some(e) = cause {
        if let Some(io) = e.downcast_ref::<std::io::Error>()
            && let Some(code) = io.raw_os_error()
            && let Some(issue) = classify(code)
        {
            return Some(issue);
        }
        if e.is::<native_tls::Error>() {
            let text = e.to_string();
            let (_, n) = text.rsplit_once("(os error ")?;
            return classify(n.strip_suffix(')')?.parse().ok()?);
        }
        cause = e.source();
    }
    None
}
fn classify(code: i32) -> Option<CertificateIssue> {
    use windows_sys::Win32::Foundation::*;
    match code {
        CERT_E_CHAINING | CERT_E_UNTRUSTEDROOT | SEC_E_UNTRUSTED_ROOT => {
            Some(CertificateIssue::Untrusted)
        }
        CERT_E_CN_NO_MATCH | CERT_E_INVALID_NAME | SEC_E_WRONG_PRINCIPAL => {
            Some(CertificateIssue::Name)
        }
        CERT_E_EXPIRED | SEC_E_CERT_EXPIRED => Some(CertificateIssue::Validity),
        TRUST_E_EXPLICIT_DISTRUST | CRYPT_E_REVOKED | CERT_E_REVOKED => {
            Some(CertificateIssue::Blocked)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Windows with a matching installed root, read-only"]
    fn profiles25_installed_root() {
        assert!(contains("ROOT", DER).unwrap());
        let build = |url| ScopedVerifier::new(url, Default::default(), DER).unwrap();
        let a = build("https://first.example.invalid");
        let b = build("https://second.example.invalid");
        assert_ne!(a.host, b.host);
        assert!(!Arc::ptr_eq(&a.report, &b.report));
        *a.report.lock().unwrap() = Some(CertificateIssue::Untrusted);
        assert!(b.report.lock().unwrap().is_none());
    }
    #[test]
    fn bundled_issuers_are_not_trust_anchors() {
        use windows_sys::Win32::Foundation::*;
        let chain = complete_chain(&[ISSUERS[0].0.into()]);
        assert_eq!(chain.len(), 2);
        for issuer in &chain {
            assert_ne!(issuer.as_ref(), DER);
        }
        let mut roots = RootCertStore::empty();
        roots.add(DER.into()).unwrap();
        assert_eq!(roots.len(), 1);
        for (code, issue) in [
            (CERT_E_UNTRUSTEDROOT, CertificateIssue::Untrusted),
            (CERT_E_CHAINING, CertificateIssue::Untrusted),
            (CERT_E_EXPIRED, CertificateIssue::Validity),
            (CERT_E_CN_NO_MATCH, CertificateIssue::Name),
            (TRUST_E_EXPLICIT_DISTRUST, CertificateIssue::Blocked),
            (CERT_E_REVOKED, CertificateIssue::Blocked),
        ] {
            assert_eq!(classify(code), Some(issue))
        }
        assert_eq!(classify(10061), None);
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
    fn trust_anchor_scope() {
        assert!(verified(DER));
        let mut changed = DER.to_vec();
        changed[42] ^= 1;
        assert!(!verified(&changed));
        assert!(usable());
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
}
