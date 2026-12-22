//! Only words explicitly added to the personal dictionary are persisted.
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};
fn path(slot: u8, name: &str) -> Option<PathBuf> {
    Some(
        crate::updates::local()
            .ok()?
            .join(format!("{name}-{slot}.dat")),
    )
}
pub fn clear(slot: u8) {
    // Forget obsolete beta files only on explicit account cleanup. Never read them.
    for name in ["words", "edits", "removed"] {
        if let Some(f) = path(slot, name) {
            let _ = std::fs::remove_file(f);
        }
    }
}
fn read(f: &std::path::Path, slot: u8, account: &str) -> Option<BTreeSet<String>> {
    if account.is_empty() || f.metadata().ok()?.len() > 6 * 1024 * 1024 {
        return None;
    }
    let data = std::fs::read(f).ok()?;
    let buf = crate::drafts::protect(
        &data,
        format!("MatterFlow/words/{slot}/{account}").as_bytes(),
        false,
    )?;
    serde_json::from_slice(&buf).ok()
}
fn write(f: &std::path::Path, slot: u8, account: &str, v: &BTreeSet<String>) -> Option<()> {
    if account.is_empty() {
        return None;
    }
    std::fs::create_dir_all(f.parent()?).ok()?;
    let plain = zeroize::Zeroizing::new(serde_json::to_vec(v).ok()?);
    let data = crate::drafts::protect(
        &plain,
        format!("MatterFlow/words/{slot}/{account}").as_bytes(),
        true,
    )?;
    let tmp = f.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, &data[..])
        .and_then(|_| std::fs::rename(&tmp, &f))
        .is_err()
    {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    Some(())
}
pub fn words(slot: u8, account: &str) -> Arc<BTreeSet<String>> {
    Arc::new(
        path(slot, "words")
            .and_then(|f| read(&f, slot, account))
            .unwrap_or_default(),
    )
}
pub fn save_words(slot: u8, account: &str, v: &BTreeSet<String>) -> bool {
    path(slot, "words")
        .and_then(|f| write(&f, slot, account, v))
        .is_some()
}

#[cfg(all(test, windows))]
#[test]
fn dictionary_personal_isolated_round_trip() {
    let dir = std::env::temp_dir().join(format!("mf-words-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let f = dir.join("words.dat");
    let mut set = BTreeSet::from(["макетик".to_string(), "testword".to_string()]);
    write(&f, 2, "test/a", &set).unwrap();
    assert_eq!(read(&f, 2, "test/a").unwrap(), set);
    assert!(
        !std::fs::read(&f)
            .unwrap()
            .windows(8)
            .any(|s| s == b"testword")
    );
    assert!(read(&f, 2, "test/b").is_none() && read(&f, 1, "test/a").is_none());
    set.remove("testword");
    write(&f, 2, "test/a", &set).unwrap();
    assert_eq!(read(&f, 2, "test/a").unwrap(), set);
    std::fs::remove_file(f).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
