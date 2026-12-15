use crate::api::{Error, Result};
use std::io::{Read, Write};
use std::path::Path;

pub const SIZE: usize = 16 * 1024 * 1024;
pub fn safe_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || ". -_()".contains(*c))
        .take(106)
        .collect();
    let trimmed = clean.trim_matches([' ', '.']);
    let ext = trimmed
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let suffix = if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "pdf" | "txt" | "webp" | "zip" | "gif" | "mp3" | "mp4"
    ) {
        ""
    } else {
        ".download"
    };
    format!("MatterFlow-{trimmed}{suffix}")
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
    fn does_not_overwrite() {
        let name = safe_name("..\\..\\CON:abc.exe");
        assert!(!name.contains(['\\', '/', ':']));
        assert!(name.ends_with(".download"));
        let path = std::env::temp_dir().join(format!("flow-{:x}", rand::random::<u128>()));
        save(&path, b"first").unwrap();
        assert_eq!(save(&path, b"second").err(), Some(Error::LocalFile));
        assert_eq!(read(&path).unwrap().1, b"first");
        std::fs::remove_file(path).unwrap();
    }
}
