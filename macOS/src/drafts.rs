//! User-scoped text drafts, separate from server-side scheduled posts.
//! Never persist file bytes, upload identifiers or paths taken from a clipboard.
use crate::timeline::Drafts;
#[cfg(windows)]
use std::ptr;
use std::{collections::HashMap, path::PathBuf};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
use zeroize::Zeroizing;

#[cfg(windows)]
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
// A pending send is never replayed on startup. Save only its local text,
// reference and correlation key, never quoted content, file paths or bytes.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unconfirmed {
    pub key: String,
    pub text: String,
    pub quote: Option<String>,
    pub had_files: bool,
}
type Entries = HashMap<String, String>;
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub values: Entries,
    pub quotes: Entries,
    pub pending: HashMap<String, Unconfirmed>,
    // Channel to team for local work only. Allows a later complete roster or
    // explicit team removal to clean up drafts hidden by a partial response.
    #[serde(default)]
    pub teams: Entries,
}
impl Snapshot {
    pub fn capture(drafts: &Drafts, pending: HashMap<String, Unconfirmed>) -> Self {
        Self {
            values: drafts
                .entries()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            quotes: drafts.1.clone(),
            pending,
            teams: Entries::new(),
        }
    }

    fn decode(data: &[u8]) -> Option<Self> {
        if let Ok((values, quotes)) = serde_json::from_slice::<(Entries, Entries)>(data) {
            return Some(Self {
                values,
                quotes,
                ..Default::default()
            });
        }
        if let Ok(values) = serde_json::from_slice::<Entries>(data) {
            return Some(Self {
                values,
                ..Default::default()
            });
        }
        serde_json::from_slice(data).ok()
    }

    fn save(&self, slot: u8, binding: &str) -> Option<()> {
        let path = file(slot)?;
        if self.values.is_empty() && self.quotes.is_empty() && self.pending.is_empty() {
            return match std::fs::remove_file(path) {
                Ok(()) => Some(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(()),
                Err(_) => None,
            };
        }
        // Keep the previous encoding whenever possible.
        let plain = Zeroizing::new(
            if self.pending.is_empty() && self.teams.is_empty() {
                serde_json::to_vec(&(&self.values, &self.quotes))
            } else {
                serde_json::to_vec(self)
            }
            .ok()?,
        );
        if plain.len() > 16 << 20 {
            return None;
        }
        let encrypted = protect(&plain, binding.as_bytes(), true)?;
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
}

pub fn restore(slot: u8, server: &str, user: &str) -> Option<Snapshot> {
    let path = file(slot)?;
    match std::fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Snapshot::default()),
        Ok(meta) if meta.len() <= 17 << 20 => {}
        _ => return None,
    }
    let data = std::fs::read(path).ok()?;
    let bytes = protect(&data, scope(server, user).as_bytes(), false)?;
    Snapshot::decode(&bytes)
}

#[derive(Default)]
pub struct Checkpoint {
    // The slot can be reused by a different account after session expiry.
    owner: Option<(u8, String, String)>,
    last: Snapshot,
    task: Option<std::thread::JoinHandle<Option<Snapshot>>>,
    pub blocked: bool,
    pub next: Option<std::time::Instant>,
}
impl Checkpoint {
    pub fn open(&mut self, slot: u8, server: &str, user: &str) -> Option<Snapshot> {
        if self.blocked || self.owner.is_some() {
            return None;
        }
        let Some(snapshot) = restore(slot, server, user) else {
            self.blocked = true;
            return None;
        };
        self.owner = Some((slot, server.to_owned(), user.to_owned()));
        self.loaded(&snapshot);
        Some(snapshot)
    }
    pub fn clear_owned(&mut self, slot: u8, user: &str) {
        self.flush();
        if !self.blocked
            && let Some((owner_slot, server, owner)) = &self.owner
            && slot == *owner_slot
            && owner == user
            && !user.is_empty()
            && restore(slot, server, user).is_some()
        {
            clear(slot);
        }
    }
    pub fn flush(&mut self) -> bool {
        let Some(job) = self.task.take() else {
            return true;
        };
        let Some(saved) = job.join().ok().flatten() else {
            return false;
        };
        self.last = saved;
        true
    }
    pub fn ready(&mut self, now: std::time::Instant) -> bool {
        if self.blocked
            || self.next.is_some_and(|t| t > now)
            || self.task.as_ref().is_some_and(|t| !t.is_finished())
        {
            return false;
        }
        self.next = Some(now + std::time::Duration::from_secs(3));
        true
    }
    pub fn write(
        &mut self,
        slot: u8,
        server: &str,
        user: &str,
        data: Snapshot,
        final_write: bool,
    ) -> bool {
        if self.blocked {
            return false;
        }
        if self.owner.is_none() && self.open(slot, server, user).is_none() {
            return false;
        }
        if !self
            .owner
            .as_ref()
            .is_some_and(|(s, base, who)| *s == slot && base == server && who == user)
        {
            return false;
        }
        let ok = self.flush();
        if self.last == data && ok {
            return true;
        }
        let binding = scope(server, user);
        if final_write {
            if data.save(slot, &binding).is_none() {
                return false;
            }
            self.last = data;
            return true;
        }
        self.task = std::thread::Builder::new()
            .name("draft-checkpoint".into())
            .spawn(move || {
                data.save(slot, &binding)?;
                Some(data)
            })
            .ok();
        ok && self.task.is_some()
    }
    pub fn loaded(&mut self, snapshot: &Snapshot) {
        self.last = snapshot.clone();
    }
}
impl Drop for Checkpoint {
    fn drop(&mut self) {
        self.flush();
    }
}

#[test]
fn drafts27_legacy_and_pending_stay_separate() {
    let one = Snapshot::decode(br#"{"a":"text"}"#).unwrap();
    let two = Snapshot::decode(br#"[{"a":"text"},{"a":"quote"}]"#).unwrap();
    assert_eq!(one.values, two.values);
    assert_eq!(two.quotes["a"], "quote");
    let mut snap = two;
    snap.pending.insert(
        "a".into(),
        Unconfirmed {
            key: "key".into(),
            text: "earlier".into(),
            quote: None,
            had_files: true,
        },
    );
    let encoded = serde_json::to_vec(&snap).unwrap();
    assert!(Snapshot::decode(&encoded).unwrap() == snap);
    assert!(Snapshot::decode(b"broken").is_none());
}
#[test]
fn drafts27_isolated_round_trip() {
    if std::env::var("FLOW_DISPOSABLE_AD_FIXTURE").as_deref() != Ok("yes") {
        return;
    }
    let slot = 241;
    let path = file(slot).unwrap();
    assert!(!path.exists());
    let mut store = Checkpoint::default();
    let mut data = Snapshot::default();
    data.values
        .insert("ch".into(), "unconfirmed-draft-fixture".into());
    let server = "https://chat.example.invalid";
    assert!(store.write(slot, server, "alpha", data.clone(), false));
    assert!(store.flush());
    let bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("unconfirmed-draft-fixture"));
    assert!(restore(slot, server, "alpha").unwrap() == data);
    assert!(restore(slot, server, "beta").is_none());
    let mut second = Checkpoint::default();
    assert!(second.open(slot, server, "beta").is_none());
    second.clear_owned(slot, "beta");
    store.clear_owned(slot, "beta");
    assert!(!store.write(slot, server, "beta", Snapshot::default(), true));
    assert!(restore(slot, server, "alpha").unwrap() == data);
    store.clear_owned(slot, "alpha");
    assert!(!path.exists());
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

#[cfg(target_os = "macos")]
pub(crate) fn protect(input: &[u8], scope: &[u8], seal: bool) -> Option<Zeroizing<Vec<u8>>> {
    use aes_gcm::{
        Aes256Gcm, KeyInit, Nonce,
        aead::{Aead, Payload},
    };
    static KEY: std::sync::OnceLock<Zeroizing<[u8; 32]>> = std::sync::OnceLock::new();
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK.lock().ok()?;
    if KEY.get().is_none() {
        #[cfg(test)]
        let key = Zeroizing::new(rand::random::<[u8; 32]>());
        #[cfg(not(test))]
        let key = {
            use crate::vault::keychain;
            const ID: &str = "LocalData/v1";
            match keychain::read::<[u8; 32]>(ID).ok()? {
                Some(k) => Zeroizing::new(k),
                None if seal => {
                    let k = Zeroizing::new(rand::random::<[u8; 32]>());
                    keychain::write(ID, &*k).ok()?;
                    k
                }
                None => return None,
            }
        };
        KEY.set(key).ok()?;
    }
    drop(guard);
    let cipher = Aes256Gcm::new_from_slice(&KEY.get()?[..]).ok()?;
    if seal {
        let nonce = rand::random::<[u8; 12]>();
        let mut out = nonce.to_vec();
        out.extend(
            cipher
                .encrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: input,
                        aad: scope,
                    },
                )
                .ok()?,
        );
        Some(Zeroizing::new(out))
    } else {
        let (nonce, msg) = input.split_at_checked(12)?;
        cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg, aad: scope })
            .ok()
            .map(Zeroizing::new)
    }
}
