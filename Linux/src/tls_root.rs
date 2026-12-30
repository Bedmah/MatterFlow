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
pub(super) fn embedded_route(base: &str) -> bool {
    base.starts_with("https://") && route(&Matcher::from_system(), base) != Route::SystemOnly
}

// reqwest 0.12.28 forwards bracketed IPv6 literals verbatim to rustls
// when using CONNECT. Do not silently retry outside the corporate proxy.
pub(super) fn check_route(base: &str, matcher: &Matcher) -> Result<()> {
    let url = Url::parse(base).map_err(|_| Error::Address)?;
    if url.scheme() == "https"
        && matches!(url.host(), Some(url::Host::Ipv6(_)))
        && route(matcher, base) != Route::Direct
    {
        return Err(Error::ProxyIpv6);
    }
    Ok(())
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
}
pub(super) type Report = Arc<Mutex<Option<CertificateIssue>>>;
#[derive(Debug)]
struct ScopedVerifier {
    host: ServerName<'static>,
    inner: Arc<WebPkiServerVerifier>,
    report: Report,
}
impl ScopedVerifier {
    fn new(base: &str, report: Report, root: &'static [u8], crls: trust::Crls) -> Result<Self> {
        if !allowed() {
            return Err(Error::Address);
        }
        let url = Url::parse(base).map_err(|_| Error::Address)?;
        if url.scheme() != "https" {
            return Err(Error::Address);
        }
        let host = match url.host().ok_or(Error::Address)? {
            url::Host::Domain(name) => {
                ServerName::try_from(name.to_owned()).map_err(|_| Error::Address)?
            }
            url::Host::Ipv4(ip) => ServerName::IpAddress(ip.into()),
            url::Host::Ipv6(ip) => ServerName::IpAddress(ip.into()),
        };
        let mut roots = RootCertStore::empty();
        roots.add(root.into()).map_err(|_| Error::Address)?;
        let inner = trust::verifier(roots, crls)?;
        Ok(Self {
            host,
            inner,
            report,
        })
    }
}
#[allow(deprecated)]
pub(super) fn provider() -> Arc<rustls::crypto::CryptoProvider> {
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
        use rustls::{CertificateError as C, Error as E};
        let chain = complete_chain(sent);
        let checked = if &self.host != host {
            Err(E::InvalidCertificate(C::NotValidForName))
        } else {
            self.inner.verify_server_cert(leaf, &chain, host, ocsp, now)
        };
        let proof = checked.inspect_err(|err| {
            let issue = match err {
                E::InvalidCertificate(reason) => certificate_issue(reason),
                _ => CertificateIssue::Invalid,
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
fn config(base: &str, report: Report, crls: trust::Crls) -> Result<ClientConfig> {
    let verifier = ScopedVerifier::new(base, report, DER, crls)?;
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
    crls: trust::Crls,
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
    Ok(b.use_preconfigured_tls(config(base, report, crls)?))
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
    Purpose,
    Invalid,
    Blocked,
}

// With direct HTTPS hyper-rustls wraps tokio-rustls' io::Error in another
// io::Error. io::Error::source() can skip the wrapped value entirely.
// CONNECT has a different number of wrappers. Only a typed rustls error
// may authorize the read-only fallback.
type Cause = dyn std::error::Error + 'static;
fn causes(error: &Cause) -> impl Iterator<Item = &Cause> {
    std::iter::successors(Some(error), |&current| {
        if let Some(io) = current.downcast_ref::<std::io::Error>()
            && let Some(inner) = io.get_ref()
        {
            return Some(inner as &Cause);
        }
        current.source()
    })
    .take(32)
}

fn certificate_issue(reason: &rustls::CertificateError) -> CertificateIssue {
    use CertificateIssue::*;
    use rustls::CertificateError as C;
    match reason {
        C::UnknownIssuer => Untrusted,
        C::NotValidForName | C::NotValidForNameContext { .. } => Name,
        C::Expired | C::NotValidYet | C::ExpiredContext { .. }
            | C::NotValidYetContext { .. } => Validity,
        C::InvalidPurpose | C::InvalidPurposeContext { .. } => Purpose,
        C::Revoked => Blocked,
        _ => Invalid,
    }
}

pub(super) fn native_issue(error: &Cause) -> Option<CertificateIssue> {
    causes(error).find_map(|cause| {
        match cause.downcast_ref::<rustls::Error>()? {
            rustls::Error::InvalidCertificate(reason) => Some(certificate_issue(reason)),
            rustls::Error::InvalidCertRevocationList(_) => Some(CertificateIssue::Invalid),
            _ => None,
        }
    })
}

pub(super) fn transport_issue(error: &Cause, connecting: bool) -> Option<Error> {
    use rustls::AlertDescription as Alert;
    for cause in causes(error) {
        if let Some(rustls::Error::AlertReceived(
            Alert::CertificateRequired | Alert::NoCertificate,
        )) = cause.downcast_ref::<rustls::Error>()
        {
            return Some(Error::ClientCertificate);
        }
        // TLS 1.2 servers can send this ambiguous alert instead of
        // CertificateRequired. It is not proof that the server uses mTLS.
        if connecting && matches!(
            cause.downcast_ref::<rustls::Error>(),
            Some(rustls::Error::AlertReceived(Alert::HandshakeFailure))
        ) {
            return Some(Error::TlsHandshake);
        }
        // hyper-util 0.1.22 keeps TunnelError private. Its 407 message
        // is used only for diagnostics, never to change the trust policy.
        if connecting && cause.to_string() == "tunnel error: proxy authorization required" {
            return Some(Error::ProxyAuth);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{AlertDescription as Alert, CertificateError as C};
    use std::io;

    #[test]
    fn direct_and_tunnel_wrappers_preserve_certificate_errors() {
        for (error, expected) in [
            (C::UnknownIssuer, CertificateIssue::Untrusted),
            (C::NotValidForName, CertificateIssue::Name),
            (C::Expired, CertificateIssue::Validity),
            (C::NotValidYet, CertificateIssue::Validity),
            (C::Revoked, CertificateIssue::Blocked),
            (C::InvalidPurpose, CertificateIssue::Purpose),
            (C::BadSignature, CertificateIssue::Invalid),
        ] {
            let inner = io::Error::new(
                io::ErrorKind::InvalidData,
                rustls::Error::InvalidCertificate(error),
            );
            assert_eq!(native_issue(&inner), Some(expected));
            assert_eq!(native_issue(&io::Error::other(inner)), Some(expected));
        }
        assert_eq!(native_issue(&io::Error::other("UnknownIssuer")), None);
    }

    #[test]
    fn authentication_diagnostics_never_authorize_fallback() {
        for alert in [Alert::CertificateRequired, Alert::NoCertificate] {
            let error = io::Error::other(rustls::Error::AlertReceived(alert));
            assert_eq!(
                transport_issue(&error, false),
                Some(Error::ClientCertificate)
            );
            assert_eq!(native_issue(&error), None);
        }
        let ambiguous = rustls::Error::AlertReceived(Alert::HandshakeFailure);
        assert_eq!(transport_issue(&ambiguous, true), Some(Error::TlsHandshake));
        assert_eq!(transport_issue(&ambiguous, false), None);
        assert_eq!(native_issue(&ambiguous), None);
        let auth = io::Error::other("tunnel error: proxy authorization required");
        assert_eq!(transport_issue(&auth, true), Some(Error::ProxyAuth));
        assert_eq!(transport_issue(&auth, false), None);
        assert_eq!(native_issue(&auth), None);
    }

    #[test]
    fn ipv6_literal_is_normalized_and_never_bypasses_proxy() {
        let base = "https://[::1]:9443/team";
        let verifier = ScopedVerifier::new(base, Report::default(), DER, vec![]).unwrap();
        assert_eq!(
            verifier.host,
            ServerName::IpAddress(std::net::Ipv6Addr::LOCALHOST.into())
        );
        assert!(check_route(base, &Matcher::builder().build()).is_ok());
        let proxy = Matcher::builder().https("http://proxy.test:1234").build();
        assert_eq!(check_route(base, &proxy), Err(Error::ProxyIpv6));
        assert!(check_route("https://chat.test:9443/team", &proxy).is_ok());
        let secure = Matcher::builder().https("https://proxy.test:1234").build();
        assert_eq!(route(&secure, base), Route::SystemOnly);
    }

    #[test]
    fn pinned_issuers_are_not_additional_roots() {
        assert!(usable());
        let issuers = complete_chain(&[]);
        assert_eq!(issuers.len(), ISSUERS.len());
        assert_eq!(complete_chain(&issuers), issuers);
        let verifier = ScopedVerifier::new("https://chat.test", Report::default(), DER, vec![]).unwrap();
        for issuer in issuers {
            assert_ne!(issuer.as_ref(), DER);
            assert!(
                verifier
                    .verify_server_cert(&issuer, &[], &verifier.host, &[], UnixTime::now())
                    .is_err()
            );
        }
    }
}
