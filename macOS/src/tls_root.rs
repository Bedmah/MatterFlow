//! A policy gated, per-Api trust anchor. No certificate-store writes.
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
fn contains(store: &str) -> std::io::Result<bool> {
    let mut builder = schannel::cert_store::CertStoreBuilder::new();
    builder.read_only();
    for result in [
        builder.open_current_user(store),
        builder.open_local_machine(store),
    ] {
        match result {
            Ok(s) => {
                if s.certs().any(|c| c.to_der() == DER) {
                    return Ok(true);
                }
            }
            Err(e) if matches!(e.raw_os_error(), Some(2 | 3)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}
#[cfg(any(windows, test))]
fn custom(requested: bool, installed: bool, blocked: bool) -> bool {
    requested && !installed && !blocked
}
#[cfg(windows)]
pub(super) fn usable() -> bool {
    verified(DER)
        && custom(
            true,
            contains("ROOT").unwrap_or(true),
            contains("Disallowed").unwrap_or(true),
        )
}
#[cfg(not(windows))]
pub(super) fn usable() -> bool {
    cfg!(target_os = "macos") && verified(DER)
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
pub(super) fn attach(b: reqwest::ClientBuilder, base: &str) -> Result<reqwest::ClientBuilder> {
    if !usable() || route(&Matcher::from_system(), base) != Route::Direct {
        return Err(Error::Address);
    }
    // SecureTransport may reject the certificate before its trust callback.
    // This separate, direct-only client accepts only the bundled anchor.
    #[cfg(target_os = "macos")]
    let b = b.use_rustls_tls().tls_built_in_root_certs(false).no_proxy();
    Ok(b.add_root_certificate(reqwest::Certificate::from_der(DER)?))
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

#[cfg(windows)]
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

// No HTTP or credentials. Verify the same leaf at the same endpoint twice before
// trying the scoped client. Every subsequent connection still verifies TLS.
#[cfg(windows)]
fn diagnose(base: &str, opted_in: bool) -> Option<CertificateIssue> {
    use schannel::{
        cert_store::Memory,
        schannel_cred::{Direction, SchannelCred},
        tls_stream::Builder,
    };
    use std::{
        io,
        net::{TcpStream, ToSocketAddrs},
    };
    let policy = crate::policy::Policy::read();
    let url = Url::parse(base).ok()?;
    if !policy.allows(base)
        || url.scheme() != "https"
        || route(&Matcher::from_system(), base) != Route::Direct
    {
        return None;
    }
    let host = url.host_str()?;
    let timeout = Duration::from_secs(2);
    // The first DNS result may be an unavailable IPv6 address.
    let stream = (host, url.port_or_known_default()?)
        .to_socket_addrs()
        .ok()?
        .take(4)
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())?;
    let addr = stream.peer_addr().ok()?;
    let leaf = Arc::new(Mutex::new(Vec::new()));
    let handshake = |stream: TcpStream, extra: bool| -> io::Result<()> {
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let mut builder = Builder::new();
        builder.domain(host);
        if extra {
            let mut store = Memory::new()?;
            store.add_encoded_certificate(DER)?;
            builder.cert_store(store.into_store());
        }
        let peer = leaf.clone();
        builder.verify_callback(move |validation| {
            let checked = validation.result();
            let chain = validation.chain().ok_or(io::ErrorKind::InvalidData)?;
            let mut certs = chain.certificates();
            let first = certs.next().ok_or(io::ErrorKind::InvalidData)?;
            let mut saved = peer.lock().map_err(|_| io::ErrorKind::Other)?;
            if extra {
                if saved.as_slice() != first.to_der()
                    || (checked.is_ok() && certs.last().is_none_or(|ca| ca.to_der() != DER))
                {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            } else {
                *saved = first.to_der().to_vec();
            }
            checked
        });
        let cred = SchannelCred::builder().acquire(Direction::Outbound)?;
        match builder.connect(cred, stream) {
            Ok(_) => Ok(()),
            Err(schannel::tls_stream::HandshakeError::Failure(e)) => Err(e),
            Err(_) => Err(io::ErrorKind::WouldBlock.into()),
        }
    };
    let error = handshake(stream, false).err()?;
    let reason = classify(error.raw_os_error()?)?;
    if reason != CertificateIssue::Untrusted
        || !policy.embedded_root
        || !usable()
        || leaf.lock().ok()?.is_empty()
    {
        return Some(reason);
    }
    let second = TcpStream::connect_timeout(&addr, timeout).ok()?;
    match handshake(second, true) {
        Ok(()) if !opted_in => Some(CertificateIssue::EmbeddedRoot),
        Ok(()) => None,
        Err(e) => e.raw_os_error().and_then(classify),
    }
}
#[cfg(target_os = "macos")]
fn diagnose(base: &str, opted_in: bool) -> Option<CertificateIssue> {
    use security_framework::{
        certificate::SecCertificate,
        policy::SecPolicy,
        secure_transport::{HandshakeError, SslConnectionType, SslContext, SslProtocolSide},
    };
    use std::net::{TcpStream, ToSocketAddrs};
    let policy = crate::policy::Policy::read();
    let url = Url::parse(base).ok()?;
    if !policy.allows(base)
        || url.scheme() != "https"
        || route(&Matcher::from_system(), base) != Route::Direct
    {
        return None;
    }
    let host = url.host_str()?;
    let timeout = Duration::from_secs(2);
    let stream = (host, url.port_or_known_default()?)
        .to_socket_addrs()
        .ok()?
        .take(4)
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let mut tls = SslContext::new(SslProtocolSide::CLIENT, SslConnectionType::STREAM).ok()?;
    tls.set_peer_domain_name(host).ok()?;
    tls.set_break_on_server_auth(true).ok()?;
    // Inspect the same server chain twice before any application data is sent.
    let peer = stream.peer_addr().ok()?;
    let mut trust = match tls.handshake(stream) {
        Err(HandshakeError::Interrupted(handshake)) if handshake.server_auth_completed() => {
            handshake.context().peer_trust2().ok()??
        }
        // errSSLBadCert can precede server_auth_completed on macOS. Obtain
        // a verified chain without sending an HTTP request or credentials.
        Err(HandshakeError::Failure(e))
            if e.code() == -9808 && policy.embedded_root && usable() =>
        {
            use rustls::{ClientConfig, ClientConnection, RootCertStore};
            use security_framework::trust::SecTrust;
            let mut roots = RootCertStore::empty();
            roots.add(DER.into()).ok()?;
            let config = ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .ok()?
            .with_root_certificates(roots)
            .with_no_client_auth();
            let mut conn =
                ClientConnection::new(Arc::new(config), host.to_owned().try_into().ok()?).ok()?;
            let mut socket = TcpStream::connect_timeout(&peer, timeout).ok()?;
            socket.set_read_timeout(Some(timeout)).ok()?;
            socket.set_write_timeout(Some(timeout)).ok()?;
            conn.complete_io(&mut socket).ok()?;
            let chain = conn
                .peer_certificates()?
                .iter()
                .map(|cert| SecCertificate::from_der(cert.as_ref()))
                .collect::<std::result::Result<Vec<_>, _>>()
                .ok()?;
            let ssl = SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(host));
            SecTrust::create_with_certificates(&chain, &[ssl]).ok()?
        }
        _ => return None,
    };
    trust
        .set_policy(&SecPolicy::create_ssl(SslProtocolSide::SERVER, Some(host)))
        .ok()?;
    let failure = trust.evaluate_with_error().err()?;
    match failure.code() {
        -67602 => return Some(CertificateIssue::Name),
        -67818 | -67819 => return Some(CertificateIssue::Validity),
        -67654 | -67820 => return Some(CertificateIssue::Blocked),
        -25318 | -67843 => (),
        _ => return None,
    }
    if !policy.embedded_root || !usable() {
        return Some(CertificateIssue::Untrusted);
    }
    trust
        .set_anchor_certificates(&[SecCertificate::from_der(DER).ok()?])
        .ok()?;
    trust.set_trust_anchor_certificates_only(true).ok()?;
    if trust.evaluate_with_error().is_err() {
        return Some(CertificateIssue::Untrusted);
    }
    (!opted_in).then_some(CertificateIssue::EmbeddedRoot)
}
pub(super) async fn diagnose_failure(base: String, opted_in: bool) -> Option<CertificateIssue> {
    #[cfg(any(windows, target_os = "macos"))]
    if base.starts_with("https://") {
        return tokio::time::timeout(
            Duration::from_secs(6),
            tokio::task::spawn_blocking(move || diagnose(&base, opted_in)),
        )
        .await
        .ok()?
        .ok()?;
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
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
        for (on, installed, denied, want) in [
            (false, false, false, false),
            (true, false, false, true),
            (true, true, false, false),
            (true, false, true, false),
        ] {
            assert_eq!(custom(on, installed, denied), want)
        }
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
