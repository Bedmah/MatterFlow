use crate::api::{Error, Result};
use std::io::{Read, Write};
use std::path::Path;

/// File identity at selection, kept only in memory. Compare the descriptor too:
/// a name may be reused while the file chooser or an upload is open.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileStamp(u64, u64, u64, i64, i64, i64, i64);
impl FileStamp {
    pub fn from_metadata(m: &std::fs::Metadata) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;
        if !m.is_file() || m.len() == 0 { return Err(Error::LocalFile); }
        Ok(Self(m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()))
    }
    pub fn selected(path: &Path) -> Result<Self> {
        local(path)?;
        Self::from_metadata(&path.symlink_metadata().map_err(|_| Error::LocalFile)?)
    }
    pub fn check(self, m: &std::fs::Metadata) -> Result<()> {
        if Self::from_metadata(m)? == self { Ok(()) } else { Err(Error::FileChanged) }
    }
}

#[test]
fn replacing_a_document_even_at_same_size_requires_reselection() {
    let path = std::env::temp_dir().join(format!("mf-stamp-{:x}",rand::random::<u128>()));
    let other = path.with_extension("other");
    std::fs::write(&path, "first").unwrap();
    let stamp = FileStamp::selected(&path).unwrap();
    let open = std::fs::File::open(&path).unwrap();
    stamp.check(&open.metadata().unwrap()).unwrap();
    std::fs::write(&other, "other").unwrap();
    std::fs::rename(&other, &path).unwrap();
    assert_eq!(stamp.check(&path.metadata().unwrap()),Err(Error::FileChanged));
    std::fs::remove_file(path).unwrap();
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
    if matches!(name.rsplit('.').next().unwrap_or("").trim().to_ascii_lowercase().as_str(),
        "lnk"|"url"|"scf"|"library-ms"|"search-ms"|"searchconnector-ms"|"local"|"website"|"settingcontent-ms"|"desklink"|"pif"|"appref-ms")
        || name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("autorun.inf"){
        name.push_str(".download")
    }
    name
}
// Mark the file before handing the final name to Explorer. The ADS is
// independent of the file contents and contains no URL or credentials.
#[cfg(windows)]
pub fn mark_download(tmp:&Path)->Result<()> {
    local(tmp)?;
    let mut stream=tmp.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    let mut f=std::fs::File::create_new(stream).map_err(|_|Error::LocalFile)?;
    f.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_|Error::LocalFile)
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
        for name in ["Скрипт (1).ps1","Setup.PS1","sample.psm1","data.tar.gz","task.cmd","build.rs","LICENSE","данные.bin"]{
            assert_eq!(safe_name(name),name);
        }
        assert_eq!(safe_name("..\\..\\CON.ps1"),"_CON.ps1");
        assert!(safe_name("desktop.ini").ends_with(".download"));
        assert!(safe_name("x.URL").ends_with(".download"));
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
