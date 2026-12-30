//! Machine settings. Missing policy is distinct from an unreadable or malformed one.
use url::Url;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub managed: bool,
    pub updates: bool,
    pub in_app_updates: bool,
    pub embedded_root: bool,
    services: Option<Vec<String>>,
    trusted: Option<Vec<String>>,
}
fn origin(s: &str) -> Option<String> {
    if s.trim() != s
        || s.contains(['\\', '@'])
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let u = Url::parse(s).ok()?;
    (u.scheme() == "https"
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then(|| u.origin().ascii_serialization())
}
fn list(v: Option<String>, managed: bool) -> Option<Vec<String>> {
    if v.is_none() && !managed {
        return None;
    }
    Some(
        v.unwrap_or_default()
            .split(';')
            .map(str::trim)
            .map(|s| {
                let u = Url::parse(s).ok()?;
                if u.path() != "/" || u.query().is_some() || u.fragment().is_some() {
                    return None;
                }
                origin(s)
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default(),
    )
}
impl Policy {
    fn from_values(
        managed: bool,
        updates: Option<bool>,
        services: Option<String>,
        trusted: Option<String>,
    ) -> Self {
        Self {
            managed,
            updates: updates.unwrap_or(!managed),
            in_app_updates: updates.unwrap_or(!managed) && !managed,
            embedded_root: !managed,
            services: list(services, managed),
            trusted: list(trusted, managed),
        }
    }
    pub fn read() -> Self {
        read_policy().unwrap_or_else(|_| Self::from_values(true, None, None, None))
    }
    pub fn allows(&self, s: &str) -> bool {
        self.services
            .as_ref()
            .is_none_or(|v| origin(s).is_some_and(|x| v.contains(&x)))
    }
    pub fn trusts(&self, s: &str) -> bool {
        self.trusted
            .as_ref()
            .is_none_or(|v| origin(s).is_some_and(|x| v.contains(&x)))
    }
    pub fn restricted(&self) -> bool {
        self.managed || self.services.is_some() || self.trusted.is_some()
    }
}
fn managed_policy(data: &[u8]) -> Result<Policy, ()> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Managed {
        updates: Option<bool>,
        services: Option<String>,
        trusted: Option<String>,
        #[serde(default)]
        embedded_root: bool,
    }
    let p: Managed = serde_json::from_slice(data).map_err(|_| ())?;
    let mut policy = Policy::from_values(true, p.updates, p.services, p.trusted);
    // Administrative opt-in never broadens the service allowlist. The
    // account switch and the HTTPS-only origin check still apply.
    policy.embedded_root = p.embedded_root
        && policy
            .services
            .as_ref()
            .is_some_and(|services| !services.is_empty());
    Ok(policy)
}
const PATH: &str = "/etc/matterflow/policy.json";

/// Open WebSockets poll metadata, never a cached authorization decision for
/// new requests. Include inode for atomic replacement and ctime for chmod.
#[derive(PartialEq, Eq, Debug)]
pub(crate) struct Revision {
    file: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}
impl Revision {
    pub(crate) fn current() -> std::io::Result<Option<Self>> {
        Self::at(std::path::Path::new(PATH))
    }
    fn at(path: &std::path::Path) -> std::io::Result<Option<Self>> {
        use std::os::unix::fs::MetadataExt;
        match std::fs::metadata(path) {
            Ok(m) => Ok(Some(Self {
                file: (m.dev(), m.ino()),
                size: m.len(),
                modified: (m.mtime(), m.mtime_nsec()),
                changed: (m.ctime(), m.ctime_nsec()),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn read_policy() -> Result<Policy, ()> {
    match std::fs::read(PATH) {
        Ok(data) => managed_policy(&data),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(Policy::from_values(false, None, None, None))
        }
        _ => Err(()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_root_requires_explicit_permission_and_valid_services() {
        let defaults = managed_policy(br#"{"services":"https://chat.test"}"#).unwrap();
        assert!(!defaults.embedded_root && !defaults.updates);
        let opt_in =
            managed_policy(br#"{"services":"https://chat.test","embedded_root":true}"#).unwrap();
        assert!(opt_in.embedded_root && opt_in.allows("https://chat.test/team"));
        assert!(!opt_in.allows("https://other.test") && !opt_in.trusts("https://chat.test"));
        assert!(
            !managed_policy(br#"{"embedded_root":true}"#)
                .unwrap()
                .embedded_root
        );
        assert!(
            !managed_policy(br#"{"services":"http://chat.test","embedded_root":true}"#)
                .unwrap()
                .embedded_root
        );
        assert!(managed_policy(br#"{"embedded_root":"true"}"#).is_err());
        assert!(managed_policy(br#"{"unknown":true}"#).is_err());
    }
    #[test]
    fn websocket_revision_detects_replacement_even_at_same_size() {
        let dir = std::env::temp_dir().join(format!("matterflow-policy-{}", rand::random::<u64>()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("policy.json");
        let next = dir.join("next.json");
        assert_eq!(Revision::at(&path).unwrap(), None);
        std::fs::write(&path, "{}").unwrap();
        let old = Revision::at(&path).unwrap();
        assert_eq!(Revision::at(&path).unwrap(), old);
        std::fs::write(&next, "[]").unwrap();
        std::fs::rename(next, &path).unwrap();
        assert_ne!(Revision::at(&path).unwrap(), old);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(Revision::at(&path).unwrap(), None);
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn local_denial_is_distinct_from_url_validation_and_http_403() {
        use crate::api::{check_policy, Error};
        let base = "https://chat.test/team";
        let restricted = managed_policy(br#"{"services":"https://chat.test"}"#).unwrap();
        assert_eq!(check_policy(&restricted, base, false), Ok(()));
        assert_eq!(check_policy(&restricted, base, true), Err(Error::Policy));
        assert_eq!(check_policy(&restricted, "https://other.test", false), Err(Error::Policy));
        let broken = Policy::from_values(true, None, None, None);
        assert_eq!(check_policy(&broken, base, false), Err(Error::Policy));
    }
    #[test]
    fn controls_fail_closed() {
        let p = Policy::from_values(
            true,
            None,
            Some("https://CHAT.example.org:443;https://web.example.org:8443".into()),
            None,
        );
        assert!(
            p.allows("https://chat.example.org/sub")
                && !p.updates
                && !p.trusts("https://chat.example.org")
        );
        for s in [
            "http://chat.example.org",
            "https://web.example.org",
            "https://chat.example.org.attacker.invalid",
            "https://chat.example.org@x.invalid",
        ] {
            assert!(!p.allows(s))
        }
        assert!(
            !Policy::from_values(
                false,
                None,
                Some("https://chat.example.org;bad".into()),
                None
            )
            .allows("https://chat.example.org")
        );
        assert!(!Policy::from_values(true, None, None, None).allows("https://chat.example.org"));
        assert!(!Policy::from_values(false, Some(false), None, None).updates);
    }
}
