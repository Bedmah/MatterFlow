//! Independent credential targets. No plaintext fallback.
use crate::api::{Error, Result, Session};
#[cfg(windows)]
pub(crate) mod windows {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::Credentials::*,
    };
    use zeroize::Zeroizing;
    fn target(key: &str) -> Vec<u16> {
        key.encode_utf16().chain([0]).collect()
    }
    pub fn read<T: serde::de::DeserializeOwned>(key: &str) -> Result<Option<T>> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: NUL terminated key lives through the call. A successful CredReadW
        // returns the complete allocation, including its blob, valid until CredFree.
        unsafe {
            if CredReadW(target(key).as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                return if GetLastError() == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(Error::Vault)
                };
            }
            let cred = &*ptr;
            let result = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                Err(Error::Vault)
            } else {
                let data = std::slice::from_raw_parts(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                serde_json::from_slice(data)
                    .map(Some)
                    .map_err(|_| Error::Vault)
            };
            CredFree(ptr.cast());
            result
        }
    }
    pub fn write<T: serde::Serialize>(key: &str, s: &T) -> Result<()> {
        let mut name = target(key);
        let mut user = target("MatterFlow");
        let mut bytes = Zeroizing::new(serde_json::to_vec(s).map_err(|_| Error::Vault)?);
        if bytes.len() > 2560 {
            return Err(Error::Vault);
        }
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            UserName: user.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: buffers above remain live while the OS copies the credential.
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            Err(Error::Vault)
        } else {
            Ok(())
        }
    }
    pub fn clear(key: &str) -> Result<()> {
        // SAFETY: the target string is NUL terminated and valid during the call.
        unsafe {
            if CredDeleteW(target(key).as_ptr(), CRED_TYPE_GENERIC, 0) == 0
                && GetLastError() != ERROR_NOT_FOUND
            {
                Err(Error::Vault)
            } else {
                Ok(())
            }
        }
    }
    #[cfg(test)]
    #[tokio::test]
    #[ignore = "requires isolated Team Edition fixture and FLOW_TEST_PASSWORD"]
    async fn restore_real_session() {
        use crate::api::Api;
        let key = format!("MatterFlow/Test/{:032x}", rand::random::<u128>());
        let pw = std::env::var("FLOW_TEST_PASSWORD").unwrap();
        let (api, u) = Api::new("http://127.0.0.1:18065")
            .unwrap()
            .login("flowanna", &pw, "")
            .await
            .unwrap();
        write(&key, &api.session(&u)).unwrap();
        drop(api);
        let session = read::<Session>(&key).unwrap().unwrap();
        clear(&key).unwrap();
        let fresh = Api::restore(&session).unwrap();
        assert_eq!(fresh.me().await.unwrap().id, u.id);
        fresh.logout().await.unwrap();
    }
    #[cfg(test)]
    #[test]
    fn vault_roundtrip() {
        let key = format!("MatterFlow/Test/{:032x}", rand::random::<u128>());
        let sample: Session = serde_json::from_str(
            r#"{"base":"https://example.invalid/chat","token":"only-synthetic","user_id":"test"}"#,
        )
        .unwrap();
        write(&key, &sample).unwrap();
        let restored = read::<Session>(&key).unwrap().unwrap();
        clear(&key).unwrap();
        assert!(read::<Session>(&key).unwrap().is_none());
        assert_eq!(restored.base, sample.base);
        assert!(serde_json::to_vec(&sample).unwrap() == serde_json::to_vec(&restored).unwrap());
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

pub fn load(slot: u8) -> Result<Option<Session>> {
    windows::read(&target(slot))
}

pub fn save(slot: u8, s: &Session) -> Result<()> {
    windows::write(&target(slot), s)
}

pub fn forget(slot: u8) -> Result<()> {
    windows::clear(&target(slot))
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

#[cfg(target_os = "macos")]
pub(crate) mod keychain {
    use super::*;
    use security_framework::passwords::*;
    use zeroize::Zeroizing;
    const SERVICE: &str = "io.matterflow.desktop";
    pub fn read<T: serde::de::DeserializeOwned>(key: &str) -> Result<Option<T>> {
        match get_generic_password(SERVICE, key) {
            Ok(bytes) => serde_json::from_slice(&Zeroizing::new(bytes))
                .map(Some)
                .map_err(|_| Error::Vault),
            Err(e) if e.code() == -25300 => Ok(None),
            _ => Err(Error::Vault),
        }
    }
    pub fn write<T: serde::Serialize>(key: &str, value: &T) -> Result<()> {
        let data = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::Vault)?);
        set_generic_password(SERVICE, key, &data).map_err(|_| Error::Vault)
    }
    pub fn clear(key: &str) -> Result<()> {
        match delete_generic_password(SERVICE, key) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            _ => Err(Error::Vault),
        }
    }
}
#[cfg(target_os = "macos")]
pub(crate) use keychain as windows;
