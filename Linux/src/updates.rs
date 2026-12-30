use std::{
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::PathBuf,
};
pub fn local() -> io::Result<PathBuf> {
    let p = directories::BaseDirs::new()
        .ok_or(io::ErrorKind::NotFound)?
        .data_local_dir()
        .join("matterflow");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&p)?;
    let m = p.symlink_metadata()?;
    if !m.is_dir() || m.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(p)
}
pub fn parse(input: &str) -> Option<[u32; 3]> {
    let s = input
        .strip_suffix("\r\n")
        .or_else(|| input.strip_suffix('\n'))
        .unwrap_or(input);
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}
const POINTER_LIMIT: usize = 4096;

// Match the shared platform manifest. Invalid or duplicate entries must never
// turn a malformed file into an update offer.
pub fn linux_version(raw: &str) -> Option<&str> {
    if raw.len() > POINTER_LIMIT {
        return None;
    }
    let mut keys = std::collections::HashSet::new();
    let mut linux = None;
    for line in raw
        .strip_prefix('\u{feff}')
        .unwrap_or(raw)
        .lines()
        .map(str::trim)
    {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('-')?;
        let key = key.trim().to_ascii_lowercase();
        if !key.as_bytes().first()?.is_ascii_alphabetic()
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return None;
        }
        let v = value.trim().strip_prefix('"')?.strip_suffix('"')?;
        parse(v)?;
        if key == "linux" {
            linux = Some(v)
        }
        if !keys.insert(key) {
            return None;
        }
    }
    linux
}
pub async fn check() -> Option<String> {
    let pool = crate::api::trust::Pool::system(|| reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())).ok()?;
    let mut response = pool.current().ok()?.0
        .get("https://raw.githubusercontent.com/Bedmah/MatterFlow/main/versionall.txt")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > POINTER_LIMIT {
            return None;
        }
        bytes.extend(chunk);
    }
    linux_version(std::str::from_utf8(&bytes).ok()?).map(str::to_owned)
}
#[test]
fn separate_platforms() {
    let sample = "windows - \"9.0.0\"\nlinux - \"0.0.2\"\n";
    assert_eq!(linux_version(sample), Some("0.0.2"));
    assert!(linux_version(&sample.repeat(2)).is_none());
    assert!(linux_version("windows - \"9.0.0\"").is_none());
    assert!(linux_version("linux - \"../0.0.2\"").is_none());
}
