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
#[cfg(windows)]
fn read_policy() -> Result<Policy, ()> {
    use windows_sys::Win32::{Foundation::*, System::Registry::*};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut key = std::ptr::null_mut();
    let result = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\Policies\MatterFlow").as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(Policy::from_values(false, None, None, None));
    }
    if result != ERROR_SUCCESS {
        return Err(());
    }
    struct Guard(HKEY);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    let _guard = Guard(key);
    let value = |name: &str, ty: u32| -> Result<Option<Vec<u8>>, ()> {
        let mut data = [0u8; 8192];
        let mut len = data.len() as u32;
        let mut kind = 0;
        let r = unsafe {
            RegQueryValueExW(
                key,
                wide(name).as_ptr(),
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut len,
            )
        };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if r != ERROR_SUCCESS || kind != ty {
            return Err(());
        }
        Ok(Some(data[..len as usize].to_vec()))
    };
    let flag = |name| match value(name, REG_DWORD)?.as_deref() {
        Some([0, 0, 0, 0]) => Ok(Some(false)),
        Some([1, 0, 0, 0]) => Ok(Some(true)),
        None => Ok(None),
        _ => Err(()),
    };
    let string = |name| -> Result<Option<String>, ()> {
        let Some(v) = value(name, REG_SZ)? else {
            return Ok(None);
        };
        if v.len() % 2 != 0 {
            return Err(());
        }
        let mut words = v
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>();
        if words.pop() != Some(0) || words.contains(&0) {
            return Err(());
        }
        Ok(Some(String::from_utf16(&words).map_err(|_| ())?))
    };
    let mut policy = Policy::from_values(
        flag("Managed")?.unwrap_or(false),
        flag("AllowUpdates")?,
        string("ServiceOrigins")?,
        string("TrustedOrigins")?,
    );
    policy.in_app_updates = policy.updates && flag("AllowInAppUpdates")?.unwrap_or(!policy.managed);
    policy.embedded_root = flag("AllowEmbeddedRoot")?.unwrap_or(!policy.managed);
    Ok(policy)
}
#[cfg(target_os = "macos")]
fn read_policy() -> Result<Policy, ()> {
    use std::sync::Mutex;
    use std::time::SystemTime;
    // Load the device configuration profile. Never use user-editable defaults
    // as administrative settings. A malformed profile fails closed.
    let file = std::path::Path::new("/Library/Managed Preferences/io.matterflow.desktop.plist");
    let metadata = match file.symlink_metadata() {
        Ok(m) if m.is_file() && m.len() <= 65536 => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Policy::from_values(false, None, None, None));
        }
        _ => return Err(()),
    };
    static LAST: Mutex<Option<(SystemTime, Policy)>> = Mutex::new(None);
    let modified = metadata.modified().map_err(|_| ())?;
    let mut lock = LAST.lock().map_err(|_| ())?;
    if let Some((at, p)) = &*lock
        && *at == modified
    {
        return Ok(p.clone());
    }
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(file)
        .output()
        .map_err(|_| ())?;
    if !out.status.success() {
        return Err(());
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Settings {
        managed: Option<bool>,
        allow_updates: Option<bool>,
        allow_embedded_root: Option<bool>,
        service_origins: Option<String>,
        trusted_origins: Option<String>,
    }
    let cfg: Settings = serde_json::from_slice(&out.stdout).map_err(|_| ())?;
    let mut p = Policy::from_values(
        cfg.managed.unwrap_or(true),
        cfg.allow_updates,
        cfg.service_origins,
        cfg.trusted_origins,
    );
    p.embedded_root = cfg.allow_embedded_root.unwrap_or(!p.managed);
    p.in_app_updates = false;
    *lock = Some((modified, p.clone()));
    Ok(p)
}
#[cfg(test)]
mod tests {
    use super::*;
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
