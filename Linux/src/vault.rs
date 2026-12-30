//! Independent credential targets. No plaintext fallback.
use crate::api::{Error, Result, Session};
pub(crate) mod secrets {
    use super::*;
    use zeroize::Zeroizing;
    fn entry(key: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("MatterFlow", key).map_err(|_| Error::Vault)
    }
    pub fn read<T: serde::de::DeserializeOwned>(key: &str) -> Result<Option<T>> {
        match entry(key)?.get_secret() {
            Ok(data) => serde_json::from_slice(&Zeroizing::new(data))
                .map(Some)
                .map_err(|_| Error::Vault),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Error::Vault),
        }
    }
    pub fn write<T: serde::Serialize>(key: &str, value: &T) -> Result<()> {
        let data = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::Vault)?);
        entry(key)?.set_secret(&data).map_err(|_| Error::Vault)
    }
    pub fn clear(key: &str) -> Result<()> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            _ => Err(Error::Vault),
        }
    }
}
const KEY: &str = "MatterFlow/Session/v1";

fn target(slot: u8) -> String {
    if slot == 0 {
        KEY.into()
    } else {
        format!("{KEY}/{slot}")
    }
}
// A failed or interrupted logout must never turn into an automatic login.
fn marker(slot: u8) -> Result<std::path::PathBuf> {
    Ok(crate::updates::local()
        .map_err(|_| Error::Vault)?
        .join(format!("logout-{slot}.pending")))
}
pub fn pending(slot: u8) -> Result<bool> {
    marker(slot)?.try_exists().map_err(|_| Error::Vault)
}
pub fn begin_forget(slot: u8) -> Result<()> {
    std::fs::File::create(marker(slot)?)
        .and_then(|f| f.sync_all())
        .map_err(|_| Error::Vault)
}
pub fn finish_forget(slot: u8) -> Result<()> {
    clear_session(slot, false)
}
/// Authentication expired. Invalidate the credential with exactly the same
/// crash barrier as a manual logout, but leave the encrypted, scoped text.
pub fn finish_expired(slot: u8) -> Result<()> {
    clear_session(slot, true)
}
fn clear_session(slot: u8, retain_drafts: bool) -> Result<()> {
    forget(slot)?;
    if secrets::read::<Session>(&target(slot))?.is_some() {
        return Err(Error::Vault);
    }
    crate::peer_progress::Journal::clear(slot);
    crate::dictionary::clear(slot);
    crate::downloads::clear(slot);
    if !crate::directory::clear(slot) {
        return Err(Error::LocalFile);
    }
    let path = marker(slot)?;
    if !retain_drafts {
        crate::drafts::clear(slot);
        let _ = std::fs::remove_file(path.with_file_name(format!("recent-{slot}.dat")));
    }
    for name in [
        "progress",
        "words",
        "edits",
        "removed",
        "downloads",
        "drafts",
        "recent",
    ] {
        if retain_drafts && matches!(name, "drafts" | "recent") { continue; }
        if path
            .with_file_name(format!("{name}-{slot}.dat"))
            .try_exists()
            .unwrap_or(true)
        {
            return Err(Error::LocalFile);
        }
    }
    std::fs::remove_file(path).map_err(|_| Error::LocalFile)
}
pub fn load(slot: u8) -> Result<Option<Session>> {
    if pending(slot)? {
        return Err(Error::Vault);
    }
    secrets::read(&target(slot))
}
pub fn save(slot: u8, s: &Session) -> Result<()> {
    if pending(slot)? {
        return Err(Error::Vault);
    }
    secrets::write(&target(slot), s)
}
pub fn forget(slot: u8) -> Result<()> {
    secrets::clear(&target(slot))
}
/// Only change the preference on an exact identity and credential match.
/// Enabling extra trust requires /users/me. A refusal may precede the retry.
/// A delayed reply must never replace a different login in the same slot.
pub fn save_trust(slot: u8, authenticated: &Session) -> Result<()> {
    let mut current = load(slot)?.ok_or(Error::Vault)?;
    current.embedded_root = authenticated.embedded_root;
    current.system_only = authenticated.system_only;
    if &current != authenticated {
        return Err(Error::Vault);
    }
    save(slot, &current)
}

#[test]
#[ignore = "uses isolated XDG data and an isolated Secret Service session"]
fn linux_draft_is_bound_to_logout_completion() {
    let slot = 253;
    assert!(!pending(slot).unwrap());
    assert!(load(slot).unwrap().is_none());
    let session: Session =
        serde_json::from_str(r#"{"base":"https://qa.invalid","token":"test","user_id":"dummy"}"#)
            .unwrap();
    save(slot, &session).unwrap();
    let mut drafts = crate::timeline::Drafts::default();
    *drafts.text("thread") = "not delivered".into();
    crate::drafts::save(slot, &session.base, &session.user_id, &drafts).unwrap();
    begin_forget(slot).unwrap();
    assert!(pending(slot).unwrap());
    assert!(load(slot).is_err());
    assert!(save(slot, &session).is_err());
    assert!(crate::drafts::restore(slot, &session.base, &session.user_id).is_some());
    finish_expired(slot).unwrap();
    assert!(load(slot).unwrap().is_none());
    assert!(crate::drafts::restore(slot, &session.base, "another").is_none());
    assert!(crate::drafts::restore(slot, &session.base, &session.user_id).is_some());
    save(slot,&session).unwrap();
    begin_forget(slot).unwrap();
    finish_forget(slot).unwrap();
    assert!(!pending(slot).unwrap());
    assert!(load(slot).unwrap().is_none());
    assert!(crate::drafts::restore(slot, &session.base, &session.user_id).is_none());
}

// An opt-out exists even before the first successful login. Store no address,
// credential or positive grant on disk. A failed read must never widen trust.
fn restriction(slot: u8, base: &str) -> Result<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let key = Sha256::digest(crate::api::normalize(base)?.as_bytes());
    Ok(crate::updates::local()
        .map_err(|_| Error::LocalFile)?
        .join(format!("system-only-{slot}-{key:x}")))
}

pub fn system_only(slot: u8, base: &str) -> Result<bool> {
    match restriction(slot, base)?.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::LocalFile),
    }
}

pub fn restrict_trust(slot: u8, base: &str) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = restriction(slot, base)?;
    match std::fs::File::options().create_new(true).write(true).mode(0o600).open(path) {
        Ok(file) => file.sync_all().map_err(|_| Error::LocalFile),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(Error::LocalFile),
    }
}

/// Call only after successful authentication with the chosen trust policy.
pub fn clear_restriction(slot: u8, base: &str) -> Result<()> {
    match std::fs::remove_file(restriction(slot, base)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Error::LocalFile),
    }
}

#[test]
#[ignore = "uses isolated XDG data"]
fn opt_out_survives_without_credentials_and_is_scoped() {
    let base = "https://CHAT.invalid:443/mm/";
    let normalized = "https://chat.invalid/mm";
    restrict_trust(248, base).unwrap();
    restrict_trust(248, normalized).unwrap();
    assert!(system_only(248, normalized).unwrap());
    assert!(!system_only(249, normalized).unwrap());
    assert!(!system_only(248, "chat.invalid/other").unwrap());
    assert!(!system_only(248, "chat.invalid:9443/mm").unwrap());
    assert!(!restriction(248, base).unwrap().file_name().unwrap().to_string_lossy().contains("chat"));
    clear_restriction(248, normalized).unwrap();
    assert!(!system_only(248, base).unwrap());
}
