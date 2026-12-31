//! Encrypted text drafts, separate from server-side scheduled posts.
//! Never persist file bytes, upload identifiers or paths taken from a clipboard.
use crate::timeline::Drafts;
use crate::vault::secrets;
use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};
use std::{collections::HashMap, path::PathBuf};
use zeroize::Zeroizing;
pub(crate) fn protect(input: &[u8], scope: &[u8], seal: bool) -> Option<Zeroizing<Vec<u8>>> {
    static KEY: std::sync::Mutex<Option<Zeroizing<[u8; 32]>>> = std::sync::Mutex::new(None);
    let mut key = KEY.lock().ok()?;
    if key.is_none() {
        const NAME: &str = "MatterFlow/Local/v1";
        *key = Some(match secrets::read::<[u8; 32]>(NAME).ok()? {
            Some(k) => Zeroizing::new(k),
            None if seal => {
                let k = Zeroizing::new(rand::random::<[u8; 32]>());
                secrets::write(NAME, &*k).ok()?;
                k
            }
            _ => return None,
        });
    }
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()?.as_slice()).ok()?;
    drop(key);
    let bytes = if seal {
        let nonce = rand::random::<[u8; 12]>();
        let mut data = nonce.to_vec();
        data.extend(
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
        data
    } else {
        let (nonce, msg) = input.split_at_checked(12)?;
        cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg, aad: scope })
            .ok()?
    };
    Some(Zeroizing::new(bytes))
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
    save_pending(slot, server, user, drafts, &Outbox::new())
}
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unsent {
    pub key: String,
    pub text: String,
    pub quote: Option<String>,
    #[serde(default)]
    pub attachments: usize,
}
pub type Outbox = HashMap<String, Unsent>;
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    pub drafts: Drafts,
    pub pending: Outbox,
    pub teams: HashMap<String, String>,
}
pub fn save_pending(
    slot: u8,
    server: &str,
    user: &str,
    drafts: &Drafts,
    pending: &Outbox,
) -> Option<()> {
    save_scoped(slot, server, user, drafts, pending, &HashMap::new())
}
pub fn save_scoped(
    slot: u8,
    server: &str,
    user: &str,
    drafts: &Drafts,
    pending: &Outbox,
    teams: &HashMap<String, String>,
) -> Option<()> {
    let data = drafts.entries().collect::<HashMap<_, _>>();
    if data.is_empty() && drafts.1.is_empty() && drafts.2.is_empty() && pending.is_empty() {
        match std::fs::remove_file(file(slot)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return None,
            _ => {}
        }
        return Some(());
    }
    let plain = Zeroizing::new(if !teams.is_empty() {
        serde_json::to_vec(&(data, &drafts.1, pending, &drafts.2, teams)).ok()?
    } else if !drafts.2.is_empty() {
        serde_json::to_vec(&(data, &drafts.1, pending, &drafts.2)).ok()?
    } else if pending.is_empty() {
        serde_json::to_vec(&(data, &drafts.1)).ok()?
    } else {
        serde_json::to_vec(&(data, &drafts.1, pending)).ok()?
    });
    if plain.len() > 16 << 20 {
        return None;
    }
    let encrypted = protect(&plain, scope(server, user).as_bytes(), true)?;
    let path = file(slot)?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    if std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .and_then(|mut f| f.write_all(&encrypted).and_then(|_| f.sync_data()))
        .and_then(|_| std::fs::rename(&tmp, path))
        .is_err()
    {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    Some(())
}
pub fn restore(slot: u8, server: &str, user: &str) -> Option<Drafts> {
    restore_pending(slot, server, user).map(|p| p.0)
}
pub fn restore_pending(slot: u8, server: &str, user: &str) -> Option<(Drafts, Outbox)> {
    load_pending(slot, server, user).ok().flatten()
}

/// Only a missing file is an empty profile. A read, authentication or decoding
/// failure must not authorize the next autosave to replace the original.
pub fn load_pending(
    slot: u8,
    server: &str,
    user: &str,
) -> std::io::Result<Option<(Drafts, Outbox)>> {
    Ok(load_scoped(slot, server, user)?.map(|s| (s.drafts, s.pending)))
}
pub fn load_scoped(slot: u8, server: &str, user: &str) -> std::io::Result<Option<Snapshot>> {
    use std::{
        io::{ErrorKind, Read},
        os::unix::fs::OpenOptionsExt,
    };
    let path = file(slot).ok_or(ErrorKind::PermissionDenied)?;
    let f = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    const MAX: u64 = 17 << 20;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > MAX {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut data = Vec::new();
    f.take(MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX {
        return Err(ErrorKind::InvalidData.into());
    }
    let bytes =
        protect(&data, scope(server, user).as_bytes(), false).ok_or(ErrorKind::InvalidData)?;
    decode_scoped(&bytes)
        .map(Some)
        .ok_or_else(|| ErrorKind::InvalidData.into())
}

#[cfg(test)]
fn decode(bytes: &[u8]) -> Option<(Drafts, Outbox)> {
    decode_scoped(bytes).map(|s| (s.drafts, s.pending))
}
fn decode_scoped(bytes: &[u8]) -> Option<Snapshot> {
    type Entries = HashMap<String, String>;
    type Counts = HashMap<String, usize>;
    let mut teams = Entries::new();
    let (values, targets, pending, counts) =
        serde_json::from_slice::<(Entries, Entries, Outbox, Counts, Entries)>(bytes)
            .map(|(a, b, c, d, e)| {
                teams = e;
                (a, b, c, d)
            })
            .or_else(|_| serde_json::from_slice::<(Entries, Entries, Outbox, Counts)>(bytes))
            .or_else(|_| {
                serde_json::from_slice::<(Entries, Entries, Outbox)>(bytes)
                    .map(|(a, b, c)| (a, b, c, Counts::new()))
            })
            .or_else(|_| {
                serde_json::from_slice::<(Entries, Entries)>(bytes)
                    .map(|(a, b)| (a, b, Outbox::new(), Counts::new()))
            })
            .or_else(|_| {
                serde_json::from_slice::<Entries>(bytes)
                    .map(|m| (m, Entries::new(), Outbox::new(), Counts::new()))
            })
            .ok()?;
    if counts
        .iter()
        .any(|(key, n)| key.is_empty() || !(1..=10).contains(n))
    {
        return None;
    }
    let mut drafts = Drafts::default();
    drafts.1 = targets;
    drafts.2 = counts;
    for (key, value) in values {
        *drafts.text(&key) = value
    }
    Some(Snapshot {
        drafts,
        pending,
        teams,
    })
}
#[test]
fn older_drafts_and_attachment_only_snapshots() {
    for old in [
        r#"{"a":"text"}"#,
        r#"[{"a":"text"},{}]"#,
        r#"[{"a":"text"},{},{}]"#,
    ] {
        let (drafts, pending) = decode(old.as_bytes()).unwrap();
        assert_eq!(drafts.get("a"), "text");
        assert!(drafts.2.is_empty() && pending.is_empty());
    }
    let (d, _) = decode(br#"[{},{},{},{"room:thread":2}]"#).unwrap();
    assert!(d.has("room:thread"));
    assert_eq!(d.2["room:thread"], 2);
    assert!(decode(br#"[{},{},{},{"room":11}]"#).is_none());
    assert!(decode(br#"[{},{},{},{"room":0}]"#).is_none());
    let saved = decode_scoped(br#"[{"room":"draft"},{},{},{"room":2},{"room":"team"}]"#).unwrap();
    assert_eq!(saved.teams["room"], "team");
    assert_eq!(saved.drafts.get("room"), "draft");
    assert_eq!(saved.drafts.2["room"], 2);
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

#[test]
#[ignore = "uses an isolated Secret Service session"]
fn linux_draft_is_bound_to_account_and_tamper_evident() {
    let mut drafts = Drafts::default();
    *drafts.text("thread") = "тест".into();
    let pending = Outbox::from([(
        "thread".into(),
        Unsent {
            key: "key".into(),
            text: "сообщение".into(),
            quote: Some("ref".into()),
            attachments: 2,
        },
    )]);
    save(254, "server", "user", &drafts).unwrap();
    assert!(restore_pending(254, "server", "user").unwrap().1.is_empty());
    drafts.2.insert("files-only".into(), 3);
    save_pending(254, "server", "user", &drafts, &pending).unwrap();
    assert!(load_pending(254, "server", "other").is_err());
    assert!(restore_pending(254, "server", "other").is_none());
    assert!(restore_pending(254, "server", "user").unwrap() == (drafts, pending));
    clear(254);
    assert!(matches!(load_pending(254, "server", "user"), Ok(None)));
    let encrypted = protect(b"example", b"account1", true).unwrap();
    assert_ne!(&encrypted[..], b"example");
    assert_eq!(
        &protect(&encrypted, b"account1", false).unwrap()[..],
        b"example"
    );
    assert!(protect(&encrypted, b"account2", false).is_none());
    let mut broken = encrypted;
    broken[12] ^= 1;
    assert!(protect(&broken, b"account1", false).is_none());
}
