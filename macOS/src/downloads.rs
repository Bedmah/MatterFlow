//! A short, DPAPI-protected list of successful Save As operations.
//! Saved files themselves remain under the user's control.
use crate::{drafts::protect, files::local};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

#[derive(Serialize, Deserialize, Clone)]
pub struct Record {
    pub id: String,
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    #[serde(skip)]
    valid: Arc<AtomicBool>,
    #[serde(skip)]
    visible: Arc<AtomicBool>,
}
impl Record {
    pub fn new(id: String, path: PathBuf) -> Option<Self> {
        local(&path).ok()?;
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            id,
            path,
            size: meta.len(),
            modified: meta.modified().ok()?,
            valid: Arc::new(true.into()),
            visible: Default::default(),
        })
    }
    fn check(&self) -> bool {
        let ok = local(&self.path).is_ok()
            && self.path.symlink_metadata().is_ok_and(|m| {
                m.is_file() && m.len() == self.size && m.modified().ok() == Some(self.modified)
            });
        self.valid.store(ok, Ordering::Relaxed);
        ok
    }
    #[cfg(target_os = "macos")]
    pub fn reveal(&self) -> bool {
        self.check()
            && std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(&self.path)
                .status()
                .is_ok_and(|s| s.success())
    }
    #[cfg(windows)]
    pub fn reveal(&self) -> bool {
        use windows::{
            Win32::{
                System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
                UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems},
            },
            core::HSTRING,
        };
        if !self.check() {
            return false;
        }
        let path = HSTRING::from(self.path.as_os_str());
        // SAFETY: local absolute path, no command interpreter or file launch.
        // Explorer takes a fully qualified PIDL when the child list is empty.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let id = ILCreateFromPathW(&path);
            let ok = !id.is_null() && SHOpenFolderAndSelectItems(id, None, 0).is_ok();
            if !id.is_null() {
                ILFree(Some(id))
            }
            if com.is_ok() {
                CoUninitialize()
            }
            ok
        }
    }
}

#[derive(Default)]
pub struct History {
    rows: Vec<Record>,
    last: Option<Instant>,
}
fn file(slot: u8) -> Option<PathBuf> {
    Some(
        crate::updates::local()
            .ok()?
            .join(format!("downloads-{slot}.dat")),
    )
}
pub fn clear(slot: u8) {
    if let Some(path) = file(slot) {
        let _ = std::fs::remove_file(path);
    }
}
fn entropy(scope: &str) -> String {
    format!("MatterFlow/downloads/v1/{scope}")
}
impl History {
    pub fn get(&self, id: &str) -> Option<&Record> {
        let row = self.rows.iter().find(|r| r.id == id)?;
        row.visible.store(true, Ordering::Relaxed);
        row.valid.load(Ordering::Relaxed).then_some(row)
    }
    pub fn add(&mut self, row: Record) {
        self.rows.retain(|r| r.id != row.id && r.path != row.path);
        self.rows.insert(0, row);
        self.rows.truncate(256);
    }
    pub fn tick(&mut self, rt: &tokio::runtime::Runtime, repaint: impl FnOnce() + Send + 'static) {
        if self.rows.is_empty()
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return;
        }

        let visible: Vec<_> = self
            .rows
            .iter()
            .filter(|r| r.visible.swap(false, Ordering::Relaxed))
            .cloned()
            .collect();
        if !visible.is_empty() {
            self.last = Some(Instant::now());
            rt.spawn_blocking(move || {
                let mut changed = false;
                for r in visible {
                    changed |= r.valid.load(Ordering::Relaxed) != r.check();
                }
                if changed {
                    repaint()
                }
            });
        }
    }
    pub fn restore(slot: u8, scope: &str) -> Option<Self> {
        let path = file(slot)?;
        if path.metadata().ok()?.len() > 2 << 20 {
            return None;
        }
        let data = protect(&std::fs::read(path).ok()?, entropy(scope).as_bytes(), false)?;
        let rows: Vec<Record> = serde_json::from_slice(&data).ok()?;
        Some(Self { rows, last: None })
    }
    pub fn save(&self, slot: u8, scope: &str) -> Option<()> {
        let path = file(slot)?;
        let data = protect(
            &serde_json::to_vec(&self.rows).ok()?,
            entropy(scope).as_bytes(),
            true,
        )?;
        std::fs::create_dir_all(path.parent()?).ok()?;
        let tmp = path.with_extension(format!("{:032x}.tmp", rand::random::<u128>()));
        if std::fs::write(&tmp, &data)
            .and_then(|_| std::fs::rename(&tmp, path))
            .is_err()
        {
            let _ = std::fs::remove_file(tmp);
            return None;
        }
        Some(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_and_account_boundary() {
        let path = std::env::temp_dir().join(format!("{:032x}.txt", rand::random::<u128>()));
        std::fs::write(&path, b"file").unwrap();
        let mut h = History::default();
        h.add(Record::new("x".into(), path.clone()).unwrap());
        let row = h.get("x").unwrap();
        let encrypted = protect(
            &serde_json::to_vec(row).unwrap(),
            entropy("a").as_bytes(),
            true,
        )
        .unwrap();
        assert!(protect(&encrypted, entropy("b").as_bytes(), false).is_none());
        let restored: Record =
            serde_json::from_slice(&protect(&encrypted, entropy("a").as_bytes(), false).unwrap())
                .unwrap();
        assert!(restored.check());
        std::fs::remove_file(path).unwrap();
        assert!(!row.check());
        assert!(h.get("x").is_none());
    }
}
