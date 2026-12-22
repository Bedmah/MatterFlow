//! Windows user-scoped text drafts, separate from server-side scheduled posts.
//! Never persist file bytes, upload identifiers or paths taken from a clipboard.
use crate::timeline::Drafts;
use std::{collections::HashMap, path::PathBuf, ptr};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
use zeroize::Zeroizing;

pub(crate) fn protect(input: &[u8], scope: &[u8], seal: bool) -> Option<Zeroizing<Vec<u8>>> {
    fn blob(v: &[u8]) -> Option<CRYPT_INTEGER_BLOB> {
        Some(CRYPT_INTEGER_BLOB {
            cbData: v.len().try_into().ok()?,
            pbData: v.as_ptr().cast_mut(),
        })
    }
    let input = blob(input)?;
    let scope = blob(scope)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: immutable blobs live until return; DPAPI allocates the output with LocalAlloc.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                ptr::null(),
                &scope,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &scope,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let result =
            Zeroizing::new(std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec());
        ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData.cast());
        Some(result)
    }
}
fn file(slot: u8) -> Option<PathBuf> {
    Some(
        crate::updates::local()
            .ok()?
            .join(format!("drafts-{slot}.dat")),
    )
}
pub fn clear(slot: u8) {
    if let Some(path) = file(slot) {
        let _ = std::fs::remove_file(path);
    }
}
fn scope(server: &str, user: &str) -> String {
    format!("MatterFlow/drafts/v1/{server}\0{user}")
}
pub fn save(slot: u8, server: &str, user: &str, drafts: &Drafts) -> Option<()> {
    let data = drafts.entries().collect::<HashMap<_, _>>();
    if data.is_empty() && drafts.1.is_empty() {
        clear(slot);
        return Some(());
    }
    let plain = Zeroizing::new(serde_json::to_vec(&(data, &drafts.1)).ok()?);
    if plain.len() > 16 << 20 {
        return None;
    }
    let encrypted = protect(&plain, scope(server, user).as_bytes(), true)?;
    let path = file(slot)?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &*encrypted)
        .and_then(|_| std::fs::rename(&tmp, path))
        .is_err()
    {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    Some(())
}
pub fn restore(slot: u8, server: &str, user: &str) -> Option<Drafts> {
    let path = file(slot)?;
    if std::fs::metadata(&path).ok()?.len() > 17 << 20 {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let bytes = protect(&data, scope(server, user).as_bytes(), false)?;
    let mut drafts = Drafts::default();
    type Entries = HashMap<String, String>;
    let (values, targets) = serde_json::from_slice::<(Entries, Entries)>(&bytes)
        .or_else(|_| serde_json::from_slice::<Entries>(&bytes).map(|m| (m, Entries::default())))
        .ok()?;
    drafts.1 = targets;
    for (key, value) in values {
        *drafts.text(&key) = value
    }
    Some(drafts)
}
#[test]
fn scoped_to_account_and_server() {
    let key = scope("https://a.example.org", "u");
    let data = protect(b"test", key.as_bytes(), true).unwrap();
    assert_eq!(&**protect(&data, key.as_bytes(), false).unwrap(), b"test");
    for key in [
        scope("https://b.example.org", "u"),
        scope("https://a.example.org", "v"),
    ] {
        assert!(protect(&data, key.as_bytes(), false).is_none())
    }
}
