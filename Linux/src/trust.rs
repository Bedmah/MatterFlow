//! Rebuild pooled connections and TLS resumption state when Linux trust changes.
//! Keep CA loading in rustls-native-certs. Its PEM reader ignores CRLs, so
//! explicitly supply local PEM X509 CRLs to the same webpki verifier.
use super::{CertificateIssue, Error, Result};
use reqwest::{Client, ClientBuilder, IntoUrl, RequestBuilder};
use rustls::{
    ClientConfig, RootCertStore,
    client::WebPkiServerVerifier,
    pki_types::{CertificateRevocationListDer, pem::PemObject},
};
use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(super) type Crls = Vec<CertificateRevocationListDer<'static>>;
const INVALID: Error = Error::Certificate(CertificateIssue::Invalid);

#[derive(Clone, PartialEq, Eq, Debug)]
struct Stamp {
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

// Follow hashed symlinks and deduplicate hard links by device and inode.
// Also catches replacement without a size/mtime change and in-place updates
// to targets outside /etc/ssl/certs.
#[derive(Default, PartialEq, Eq, Debug)]
struct Files(BTreeMap<(u64, u64), (Stamp, PathBuf)>);

impl Files {
    fn current() -> Result<Self> {
        let file = env::var_os("SSL_CERT_FILE").map(PathBuf::from);
        let dirs: Vec<_> = env::var_os("SSL_CERT_DIR")
            .map(|s| {
                env::split_paths(&s)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if file.is_none() && dirs.is_empty() {
            let paths = openssl_probe::probe();
            Self::read(paths.cert_file.as_deref(), &paths.cert_dir)
        } else {
            Self::read(file.as_deref(), &dirs)
        }
    }

    fn read(file: Option<&Path>, dirs: &[PathBuf]) -> Result<Self> {
        let mut files = Self::default();
        if let Some(path) = file {
            files.add(path.to_owned())?;
        }
        for dir in dirs {
            let entries = match fs::read_dir(dir) {
                Ok(value) => value,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(INVALID),
            };
            for entry in entries {
                files.add(entry.map_err(|_| INVALID)?.path())?;
            }
        }
        Ok(files)
    }

    fn add(&mut self, path: PathBuf) -> Result<()> {
        let m = match fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(INVALID),
        };
        let stamp = Stamp {
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        };
        let entry = self
            .0
            .entry((m.dev(), m.ino()))
            .or_insert_with(|| (stamp, path.clone()));
        if path < entry.1 {
            entry.1 = path;
        }
        Ok(())
    }

    fn crls(&self) -> Result<Crls> {
        let mut crls = Crls::new();
        for (_, path) in self.0.values() {
            let data = fs::read(path).map_err(|_| INVALID)?;
            let count = data
                .split(|b| *b == b'\n')
                .filter(|line| line.starts_with(b"-----BEGIN X509 CRL"))
                .count();
            if count == 0 {
                continue;
            }
            let start = crls.len();
            for der in CertificateRevocationListDer::pem_slice_iter(&data) {
                crls.push(der.map_err(|_| INVALID)?);
            }
            if crls.len() - start != count {
                return Err(INVALID);
            }
        }
        Ok(crls)
    }
}

pub(super) fn verifier(roots: RootCertStore, crls: Crls) -> Result<Arc<WebPkiServerVerifier>> {
    WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        super::tls_root::provider(),
    )
    .with_crls(crls)
    // An issuer for which no list was provisioned retains normal Linux trust.
    // Applicable CRLs must be valid, signed and current.
    .allow_unknown_revocation_status()
    .enforce_revocation_expiration()
    .build()
    .map_err(|_| INVALID)
}

pub(super) fn native(builder: ClientBuilder, crls: Crls) -> Result<ClientBuilder> {
    if crls.is_empty() {
        return Ok(builder);
    }
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        // With no native anchors reqwest will reject every server, preserving
        // the explicit, scoped fallback path for an unknown issuer.
        return Ok(builder);
    }
    let config =
        ClientConfig::builder_with_provider(super::tls_root::provider())
            .with_safe_default_protocol_versions()
            .map_err(|_| INVALID)?
            .with_webpki_verifier(verifier(roots, crls)?)
            .with_no_client_auth();
    Ok(builder.use_preconfigured_tls(config))
}

type Make = dyn Fn(Crls) -> Result<Client> + Send + Sync;
struct Active {
    files: Files,
    client: Client,
    version: u64,
}
pub(crate) struct Pool {
    active: Mutex<Active>,
    make: Box<Make>,
    secure: bool,
}
impl Pool {
    pub(crate) fn new(
        secure: bool,
        make: impl Fn(Crls) -> Result<Client> + Send + Sync + 'static,
    ) -> Result<Self> {
        let files = if secure {
            Files::current()?
        } else {
            Files::default()
        };
        let client = make(files.crls()?)?;
        if secure && Files::current()? != files {
            return Err(INVALID);
        }
        Ok(Self {
            active: Mutex::new(Active {
                files,
                client,
                version: 0,
            }),
            make: Box::new(make),
            secure,
        })
    }

    pub(crate) fn system(make: fn() -> ClientBuilder) -> Result<Self> {
        Self::new(true, move |crls| Ok(native(make(), crls)?.build()?))
    }

    pub(crate) fn current(&self) -> Result<(Client, u64)> {
        let mut active = self.active.lock().unwrap();
        if self.secure {
            let files = Files::current()?;
            if files != active.files {
                let client = (self.make)(files.crls()?)?;
                // Never attach a new revision to a client loaded from a
                // partially updated trust store.
                if Files::current()? != files {
                    return Err(INVALID);
                }
                active.files = files;
                active.client = client;
                active.version = active.version.wrapping_add(1);
            }
        }
        Ok((active.client.clone(), active.version))
    }

    // These construct a Request only. Api::request rechecks the trust store
    // and selects the live client at dispatch, even for delayed uploads.
    pub(super) fn get(&self, url: impl IntoUrl) -> RequestBuilder {
        self.active.lock().unwrap().client.get(url)
    }
    pub(super) fn post(&self, url: impl IntoUrl) -> RequestBuilder {
        self.active.lock().unwrap().client.post(url)
    }
    pub(super) fn put(&self, url: impl IntoUrl) -> RequestBuilder {
        self.active.lock().unwrap().client.put(url)
    }
    pub(super) fn delete(&self, url: impl IntoUrl) -> RequestBuilder {
        self.active.lock().unwrap().client.delete(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{
        CertificateError,
        client::danger::ServerCertVerifier,
        pki_types::{CertificateDer, ServerName, UnixTime},
    };
    use std::{os::unix::fs::symlink, time::Duration};

    // Public, synthetic test material only. The first PEM is the issuer, then
    // revoked and valid siblings, followed by its signed v2 CRL.
    const TEST: &[u8] = include_bytes!("../tests/data/crl-fixture.txt");

    #[test]
    fn supplied_revocations_are_checked_for_the_correct_issuer() {
        let certs: Vec<_> = CertificateDer::pem_slice_iter(TEST)
            .map(|d| d.unwrap())
            .collect();
        let crl = CertificateRevocationListDer::from_pem_slice(TEST).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(certs[0].clone()).unwrap();
        let checker = verifier(roots, vec![crl]).unwrap();
        let host = ServerName::try_from("localhost").unwrap();
        let verify = |i: usize, seconds| {
            checker.verify_server_cert(
                &certs[i],
                &[],
                &host,
                &[],
                UnixTime::since_unix_epoch(Duration::from_secs(seconds)),
            )
        };
        // Fixed dates isolate revocation from workstation clocks and leaf expiry.
        let now = 1_735_689_600; // 2025-01-01
        assert!(verify(2, now).is_ok());
        let err = verify(1, now).unwrap_err();
        assert_eq!(
            super::super::tls_root::native_issue(&err),
            Some(CertificateIssue::Blocked)
        );
        assert!(matches!(
            err,
            rustls::Error::InvalidCertificate(CertificateError::Revoked)
        ));
        assert!(verify(2, 1_861_920_000).is_err()); // 2029, after nextUpdate
    }

    #[test]
    fn changing_trust_targets_is_observable_and_bad_crls_are_not_ignored() {
        let temp = env::temp_dir().join(format!("mf-trust-{:032x}", rand::random::<u128>()));
        let dir = temp.join("anchors");
        fs::create_dir(&temp).unwrap();
        fs::create_dir(&dir).unwrap();
        let file = temp.join("bundle");
        fs::write(&file, TEST).unwrap();
        symlink(&file, dir.join("hash.0")).unwrap();
        let snapshot = || Files::read(Some(&file), std::slice::from_ref(&dir)).unwrap();
        let first = snapshot();
        assert_eq!(first, snapshot());
        assert_eq!(first.crls().unwrap().len(), 1);
        let replacement = temp.join("new");
        fs::write(&replacement, TEST).unwrap();
        fs::rename(&replacement, &file).unwrap();
        let second = snapshot();
        assert_ne!(first, second);
        fs::write(&file, b"-----BEGIN X509 CRL-----\ntruncated").unwrap();
        assert_ne!(second, snapshot());
        assert_eq!(snapshot().crls().unwrap_err(), INVALID);
        fs::remove_dir_all(temp).unwrap();
    }
}
