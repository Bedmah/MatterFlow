use crate::api::{Error, Result};
use std::io::{Read, Write};
use std::path::Path;

/// A local selection is sampled off the UI thread, once, and shared across
/// retries. Neither bytes nor paths are persisted in the draft checkpoint.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) size: u64,
    modified: std::time::SystemTime,
    created: Option<std::time::SystemTime>,
}
impl Stamp {
    pub(crate) fn read(m: &std::fs::Metadata) -> Result<Self> {
        if !m.is_file() || m.len() == 0 {
            return Err(Error::LocalFile);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err(Error::LocalFile);
            }
        }
        Ok(Self {
            size: m.len(),
            modified: m.modified().map_err(|_| Error::LocalFile)?,
            created: m.created().ok(),
        })
    }
}
#[derive(Clone)]
pub struct Selection(tokio::sync::watch::Receiver<Option<Result<Stamp>>>);
impl Selection {
    pub fn begin(path: std::path::PathBuf, rt: &tokio::runtime::Runtime) -> Self {
        let (tx, rx) = tokio::sync::watch::channel(None);
        rt.spawn_blocking(move || {
            let sample = local(&path).and_then(|_| {
                let meta = path.symlink_metadata().map_err(|_| Error::LocalFile)?;
                Stamp::read(&meta)
            });
            let _ = tx.send(Some(sample));
        });
        Self(rx)
    }
    pub(crate) async fn stamp(&self) -> Result<Stamp> {
        let mut rx = self.0.clone();
        let data = *rx
            .wait_for(|x| x.is_some())
            .await
            .map_err(|_| Error::LocalFile)?;
        data.ok_or(Error::LocalFile)?
    }
}

pub const SIZE: usize = 16 * 1024 * 1024;
pub fn safe_name(name: &str) -> String {
    // Preserve the original suffix. Reject shell metadata that Explorer may
    // process while simply listing the destination folder.
    let clean: String = name.chars().filter(|c| !c.is_control()
        && !r#"<>:"/\|?*"#.contains(*c)
        && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}' | '\u{feff}')).collect();
    let clean = clean.trim_matches([' ', '.']);
    let (stem, ext) = clean
        .rsplit_once('.')
        .filter(|(_, e)| {
            !e.is_empty() && e.len() <= 16 && e.bytes().all(|c| c.is_ascii_alphanumeric())
        })
        .unwrap_or((clean, ""));
    let mut name = stem
        .chars()
        .take(100)
        .collect::<String>()
        .trim_end_matches([' ', '.'])
        .to_owned();
    if name.is_empty() {
        name = "file".into()
    }
    let device = name.split('.').next().unwrap_or("").trim().to_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    }) {
        name.insert(0, '_')
    }
    if !ext.is_empty() {
        name.push('.');
        name.push_str(ext)
    }
    if matches!(
        name.rsplit('.')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "lnk"
            | "url"
            | "scf"
            | "library-ms"
            | "search-ms"
            | "searchconnector-ms"
            | "local"
            | "website"
            | "settingcontent-ms"
            | "desklink"
            | "pif"
            | "appref-ms"
    ) || name.eq_ignore_ascii_case("desktop.ini")
        || name.eq_ignore_ascii_case("autorun.inf")
    {
        name.push_str(".download")
    }
    name
}
// Mark the file before handing the final name to Explorer. The ADS is
// independent of the file contents and contains no URL or credentials.
#[cfg(windows)]
pub fn mark_download(tmp: &Path) -> Result<()> {
    local(tmp)?;
    let mut stream = tmp.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    let mut f = std::fs::File::create_new(stream).map_err(|_| Error::LocalFile)?;
    f.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n")
        .map_err(|_| Error::LocalFile)
}
pub fn local(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
            || path.to_string_lossy().chars().skip(2).any(|c| c == ':')
        {
            return Err(Error::LocalFile);
        }
    }
    if !path.is_absolute() {
        return Err(Error::LocalFile);
    }
    Ok(())
}
pub fn read(path: &Path) -> Result<(String, Vec<u8>)> {
    local(path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.chars().any(|c| c.is_control() || "\\/\"".contains(c)))
        .ok_or(Error::LocalFile)?;
    let meta = path.symlink_metadata().map_err(|_| Error::LocalFile)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(Error::LocalFile);
    }
    if meta.len() > SIZE as u64 {
        return Err(Error::TooLarge);
    }
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| Error::LocalFile)?
        .take(SIZE as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| Error::LocalFile)?;
    if buf.len() > SIZE {
        return Err(Error::TooLarge);
    }
    Ok((name.into(), buf))
}
pub fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    local(path)?;
    let mut f = std::fs::File::create_new(path).map_err(|_| Error::LocalFile)?;
    f.write_all(bytes).map_err(|_| Error::LocalFile)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_documents_and_guards_windows_names() {
        assert_eq!(safe_name("Отчёт [2].XLSX"), "Отчёт [2].XLSX");
        assert_eq!(safe_name("CON.txt"), "_CON.txt");
        assert_eq!(safe_name("план.docx"), "план.docx");
        assert!(safe_name("ok.pdf.lnk").ends_with(".download"));
        assert!(safe_name(&format!("{}.cmd", "а".repeat(220))).ends_with(".cmd"));
    }
    #[test]
    fn preserves_non_document_suffixes() {
        for name in [
            "Скрипт (1).ps1",
            "Setup.PS1",
            "sample.psm1",
            "data.tar.gz",
            "task.cmd",
            "build.rs",
            "LICENSE",
            "данные.bin",
        ] {
            assert_eq!(safe_name(name), name);
        }
        assert_eq!(safe_name("..\\..\\CON.ps1"), "_CON.ps1");
        assert!(safe_name("desktop.ini").ends_with(".download"));
        assert!(safe_name("x.URL").ends_with(".download"));
    }
    #[test]
    fn drafts27_upload_checks_open_file_after_config() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::time::{Duration, timeout};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let path =
            std::env::temp_dir().join(format!("mf-source-{:032x}.txt", rand::random::<u128>()));
        save(&path, b"initial").unwrap();
        let selection = Selection::begin(path.clone(), &rt);
        rt.block_on(async {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let api = crate::api::Api::new(&format!("http://{}",socket.local_addr().unwrap())).unwrap();
            let upload = async {
                api.upload_selected(&"r".repeat(26), &path, Some(&selection), |_, _| {}).await
            };
            let server = async {
                let (mut client, _) = socket.accept().await.unwrap();
                let mut header = vec![];
                while !header.ends_with(b"\r\n\r\n") && header.len() < 16384 {
                    header.push(client.read_u8().await.unwrap());
                }
                assert!(header.starts_with(b"GET /api/v4/config/client"));
                std::fs::write(&path, b"different contents").unwrap();
                client.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{}").await.unwrap();
            };
            let (r, ()) = timeout(Duration::from_secs(5), async { tokio::join!(upload, server) }).await.unwrap();
            assert!(matches!(r, Err(Error::FileChanged)));
            assert!(timeout(Duration::from_millis(50), socket.accept()).await.is_err());
        });
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn does_not_overwrite() {
        let name = safe_name("..\\..\\CON:abc.exe");
        assert!(!name.contains(['\\', '/', ':']));
        assert!(name.ends_with(".exe"));
        let path = std::env::temp_dir().join(format!("flow-{:x}", rand::random::<u128>()));
        save(&path, b"first").unwrap();
        assert_eq!(save(&path, b"second").err(), Some(Error::LocalFile));
        assert_eq!(read(&path).unwrap().1, b"first");
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(target_os = "macos")]
pub fn mark_download(tmp: &Path) -> Result<()> {
    local(tmp)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    xattr::set(
        tmp,
        "com.apple.quarantine",
        format!("0081;{timestamp:x};MatterFlow;").as_bytes(),
    )
    .map_err(|_| Error::LocalFile)
}
