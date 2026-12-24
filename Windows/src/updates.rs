//! Public assets, isolated HTTP client and pinned Windows release metadata.
use crate::policy::Policy;
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::AsyncWriteExt;
#[derive(Debug)]
pub struct UpdateError;
type R<T> = Result<T, UpdateError>;
const POINTER: &str = "https://raw.githubusercontent.com/Bedmah/MatterFlow/main/versionall.txt";
const POINTER_API: &str =
    "https://api.github.com/repos/Bedmah/MatterFlow/contents/versionall.txt?ref=main";

const RELEASES: &str = "https://github.com/Bedmah/MatterFlow/releases";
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
pub fn windows_version(raw: &str) -> Option<&str> {
    if raw.len() > POINTER_LIMIT {
        return None;
    }
    let mut keys = std::collections::HashSet::new();
    let mut windows = None;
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
        if key == "windows" {
            windows = Some(v)
        }
        if !keys.insert(key) {
            return None;
        }
    }
    windows
}

pub fn filename(v: &str) -> String {
    format!("MatterFlow-{v}-Setup-x64.exe")
}
pub fn release(v: &str) -> Option<String> {
    parse(v)
        .filter(|_| v == v.trim())
        .map(|_| format!("{RELEASES}/tag/v{v}"))
}
fn approved(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "api.github.com"
                    | "raw.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
}
fn allowed() -> R<()> {
    Policy::read().updates.then_some(()).ok_or(UpdateError)
}
fn client() -> R<Client> {
    allowed()?;
    Client::builder()
        .user_agent("MatterFlow-Updates")
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() < 5 && approved(a.url()) && allowed().is_ok() {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .map_err(|_| UpdateError)
}
async fn response(c: &Client, url: &str, timeout: u64, max: usize) -> R<reqwest::Response> {
    allowed()?;
    let u = Url::parse(url).map_err(|_| UpdateError)?;
    if !approved(&u) {
        return Err(UpdateError);
    }
    fetch(c, u, timeout, max).await
}
async fn fetch(c: &Client, u: Url, timeout: u64, max: usize) -> R<reqwest::Response> {
    let raw = u.as_str() == POINTER_API;
    let request = c.get(u);
    let request = if raw {
        request.header(reqwest::header::ACCEPT, "application/vnd.github.raw+json")
    } else {
        request
    };
    let r = request
        .timeout(Duration::from_secs(timeout))
        .send()
        .await
        .map_err(|_| UpdateError)?;
    if r.status() != 200 || r.content_length().is_some_and(|n| n > max as u64) {
        return Err(UpdateError);
    }
    Ok(r)
}
async fn small(c: &Client, url: &str, max: usize) -> R<String> {
    body(response(c, url, 9, max).await?, max).await
}
async fn body(mut r: reqwest::Response, max: usize) -> R<String> {
    let mut data = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| UpdateError)? {
        if data.len() + chunk.len() > max {
            return Err(UpdateError);
        }
        data.extend_from_slice(&chunk)
    }
    String::from_utf8(data).map_err(|_| UpdateError)
}
pub async fn check() -> R<Option<(String, String)>> {
    let c = client()?;
    let manifest = match small(&c, POINTER, POINTER_LIMIT).await {
        Ok(v) => v,
        Err(_) => small(&c, POINTER_API, POINTER_LIMIT).await?,
    };
    let raw = windows_version(&manifest).ok_or(UpdateError)?;
    if parse(raw).ok_or(UpdateError)? <= parse(env!("CARGO_PKG_VERSION")).ok_or(UpdateError)? {
        return Ok(None);
    }
    let v = raw.trim_end().to_owned();
    let notes = small(
        &c,
        &format!("https://api.github.com/repos/Bedmah/MatterFlow/releases/tags/v{v}"),
        128 * 1024,
    )
    .await
    .ok()
    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    .filter(|j| j["tag_name"] == format!("v{v}") && j["draft"] == false)
    .and_then(|j| {
        j["body"].as_str().map(|b| {
            b.chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .take(500)
                .collect()
        })
    })
    .unwrap_or_default();
    allowed()?;
    Ok(Some((v, notes)))
}
fn digest(manifest: &str, filename: &str) -> R<String> {
    let mut found = None;
    for line in manifest.lines() {
        let (hash, file) = line.split_once("  ").ok_or(UpdateError)?;
        if hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || file.trim() != file
            || file.contains(['/', '\\'])
        {
            return Err(UpdateError);
        }
        if file.eq_ignore_ascii_case(filename) {
            if file != filename || found.is_some() {
                return Err(UpdateError);
            }
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found.ok_or(UpdateError)
}
fn matches_hash(hash: Sha256, expected: &str) -> bool {
    format!("{:x}", hash.finalize()) == expected
}
// Header sanity only. Publisher identity comes from the signed manifest.
fn acceptable_header(header: &[u8]) -> bool {
    if header.len() < 64 || !header.starts_with(b"MZ") {
        return false;
    }
    let off = u32::from_le_bytes(header[60..64].try_into().unwrap()) as usize;
    if header.get(off..off + 4) != Some(b"PE\0\0") {
        return false;
    }
    let opt = off + 24;
    let dirs = match header.get(opt..opt + 2) {
        Some([11, 1]) => 96,
        Some([11, 2]) => 112,
        _ => return false,
    };
    let start = opt + dirs + 32;
    header.get(start..start + 8).is_some()
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseInfo {
    format: u32,
    platform: String,
    version: String,
    minimum: String,
    build: u32,
    manual: bool,
    bytes: u64,
    sha256: String,
}
const LIMIT: usize = 256 * 1024 * 1024;
const PIN: &[u8; 72] = include_bytes!("../assets/update-public.blob");
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    Network,
    Untrusted,
    Manual,
    Disk,
    Policy,
    Launch,
}
impl From<UpdateError> for Failure {
    fn from(_: UpdateError) -> Self {
        Self::Network
    }
}
fn signed(payload: &[u8], signature: &[u8], key: &[u8; 72]) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::*;
    if signature.len() != 64 {
        return false;
    }
    let hash = Sha256::digest(payload);
    let mut alg = null_mut();
    let mut public = null_mut();
    // CNG verifies the P-256 signature over the exact UTF-8 bytes before deserialization.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_ECDSA_P256_ALGORITHM, null(), 0) != 0 {
            return false;
        }
        let mut ok = false;
        if BCryptImportKeyPair(
            alg,
            null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut public,
            key.as_ptr(),
            key.len() as u32,
            0,
        ) == 0
        {
            ok =
                BCryptVerifySignature(public, null(), hash.as_ptr(), 32, signature.as_ptr(), 64, 0)
                    == 0;
            BCryptDestroyKey(public);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        ok
    }
}
fn build_number() -> u32 {
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
    }
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    if unsafe { RtlGetVersion(&mut info) } == 0 {
        info.dwBuildNumber
    } else {
        0
    }
}
fn authenticate(
    raw: &str,
    key: &[u8; 72],
    version: &str,
    installed: &str,
    build: u32,
) -> Result<ReleaseInfo, Failure> {
    use base64::Engine;
    let env: Envelope = serde_json::from_str(raw).map_err(|_| Failure::Untrusted)?;
    let sig = base64::engine::general_purpose::STANDARD
        .decode(env.signature)
        .map_err(|_| Failure::Untrusted)?;
    if !signed(env.payload.as_bytes(), &sig, key) {
        return Err(Failure::Untrusted);
    }
    let i: ReleaseInfo = serde_json::from_str(&env.payload).map_err(|_| Failure::Untrusted)?;
    let current = parse(installed).ok_or(Failure::Untrusted)?;
    if i.version != version
        || version.trim() != version
        || parse(version).ok_or(Failure::Untrusted)? <= current
        || i.platform != "windows-x64"
        || i.bytes == 0
        || i.bytes > LIMIT as u64
        || i.sha256.len() != 64
        || !i.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Failure::Untrusted);
    }
    if i.format != 1
        || i.manual
        || build < i.build
        || current < parse(&i.minimum).ok_or(Failure::Untrusted)?
        || !cfg!(target_arch = "x86_64")
    {
        return Err(Failure::Manual);
    }
    Ok(i)
}

fn permitted() -> Result<(), Failure> {
    Policy::read()
        .in_app_updates
        .then_some(())
        .ok_or(Failure::Policy)
}
struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}
pub struct Ready {
    // Deny writes and deletes through the last verification and CreateProcess.
    locked: Option<std::fs::File>,
    path: PathBuf,
    version: String,
    _dir: Staging,
    launched: bool,
}
impl Drop for Ready {
    fn drop(&mut self) {
        drop(self.locked.take());
        if !self.launched {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
impl Ready {
    pub fn launch(&mut self, expected: &str) -> Result<std::process::Child, Failure> {
        permitted()?;
        if self.version != expected || self.launched || self.locked.is_none() {
            return Err(Failure::Launch);
        }
        let mut cmd = std::process::Command::new(&self.path);
        cmd.current_dir(&self._dir.0)
            .arg("/S")
            .arg(concat!("/InApp=", env!("CARGO_PKG_VERSION")));
        let child = cmd.spawn().map_err(|_| Failure::Launch)?;
        self.launched = true;
        Ok(child)
    }
}
fn plain_dir(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}
fn lock_and_verify(path: &Path, i: &ReleaseInfo) -> Result<std::fs::File, Failure> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(|_| Failure::Disk)?;
    let m = f.metadata().map_err(|_| Failure::Disk)?;
    if !m.is_file() || m.len() != i.bytes {
        return Err(Failure::Untrusted);
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0; 65536];
    let mut first = true;
    loop {
        let n = f.read(&mut buf).map_err(|_| Failure::Disk)?;
        if first && !acceptable_header(&buf[..n]) {
            return Err(Failure::Untrusted);
        }
        if n == 0 {
            break;
        }
        first = false;
        hash.update(&buf[..n]);
    }
    if !matches_hash(hash, &i.sha256) {
        return Err(Failure::Untrusted);
    }
    Ok(f)
}
async fn stage(
    mut r: reqwest::Response,
    i: ReleaseInfo,
    base: PathBuf,
    progress: impl Fn(u64, u64),
) -> Result<Ready, Failure> {
    if r.content_length().is_some_and(|n| n != i.bytes) {
        return Err(Failure::Untrusted);
    }
    let parent = base.join("Updates");
    if !plain_dir(&base) {
        return Err(Failure::Disk);
    }
    if !parent.exists() {
        std::fs::create_dir(&parent).map_err(|_| Failure::Disk)?
    }
    if !plain_dir(&parent) {
        return Err(Failure::Disk);
    }
    let path = parent.join(format!("{:032x}", rand::random::<u128>()));
    std::fs::create_dir(&path).map_err(|_| Failure::Disk)?;
    let dir = Staging(path);
    let part = Partial(dir.0.join("download.partial"));
    let file = dir.0.join(filename(&i.version));
    let mut out = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&part.0)
        .await
        .map_err(|_| Failure::Disk)?;
    let mut count = 0;
    let mut last = std::time::Instant::now();
    progress(0, i.bytes);
    while let Some(chunk) = r.chunk().await.map_err(|_| Failure::Network)? {
        count += chunk.len() as u64;
        if count > i.bytes {
            return Err(Failure::Untrusted);
        }
        out.write_all(&chunk).await.map_err(|_| Failure::Disk)?;
        if last.elapsed() >= Duration::from_millis(100) || count == i.bytes {
            progress(count, i.bytes);
            last = std::time::Instant::now()
        }
    }
    if count != i.bytes {
        return Err(Failure::Untrusted);
    }
    out.sync_all().await.map_err(|_| Failure::Disk)?;
    drop(out);
    std::fs::rename(&part.0, &file).map_err(|_| Failure::Disk)?;
    let mut ready = Ready {
        path: file,
        locked: None,
        version: i.version.clone(),
        _dir: dir,
        launched: false,
    };
    tokio::task::spawn_blocking(move || {
        ready.locked = Some(lock_and_verify(&ready.path, &i)?);
        Ok(ready)
    })
    .await
    .map_err(|_| Failure::Disk)?
}
pub async fn download(v: &str, progress: impl Fn(u64, u64)) -> Result<Ready, Failure> {
    permitted()?;
    if v != v.trim()
        || parse(v).ok_or(Failure::Untrusted)? <= parse(env!("CARGO_PKG_VERSION")).unwrap()
    {
        return Err(Failure::Untrusted);
    }
    let c = client()?;
    let url = format!("{RELEASES}/download/v{v}");
    let manifest = small(&c, &format!("{url}/MatterFlow-Windows.json"), 8192).await?;
    let info = authenticate(&manifest, PIN, v, env!("CARGO_PKG_VERSION"), build_number())?;
    let name = filename(v);
    permitted()?;
    let sums = small(&c, &format!("{url}/SHA256SUMS.txt"), 8192).await?;
    if digest(&sums, &name).map_err(|_| Failure::Untrusted)? != info.sha256 {
        return Err(Failure::Untrusted);
    }
    permitted()?;
    let r = response(&c, &format!("{url}/{name}"), 300, LIMIT).await?;
    let ready = stage(r, info, local().map_err(|_| Failure::Disk)?, progress).await?;
    permitted()?;
    Ok(ready)
}
pub fn cleanup() {
    let Ok(base) = local() else { return };
    let root = base.join("Updates");
    if !plain_dir(&base) || !plain_dir(&root) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for d in entries.flatten().take(128) {
        let key = d.file_name();
        let k = key.to_string_lossy();
        if k.len() != 32 || !k.bytes().all(|b| b.is_ascii_hexdigit()) || !plain_dir(&d.path()) {
            continue;
        }
        let Ok(items) = std::fs::read_dir(d.path()) else {
            continue;
        };
        for f in items.flatten().take(4) {
            let name = f.file_name();
            let n = name.to_string_lossy();
            let setup = n
                .strip_prefix("MatterFlow-")
                .and_then(|v| v.strip_suffix("-Setup-x64.exe"))
                .and_then(parse);
            if setup.is_none() && n != "download.partial" {
                continue;
            }
            let old = f
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|v| v.elapsed().ok())
                .is_some_and(|v| v.as_secs() > 86400);
            if (old || setup == parse(env!("CARGO_PKG_VERSION")))
                && f.file_type().is_ok_and(|m| m.is_file())
            {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let _ = std::fs::remove_dir(d.path());
    }
}
pub fn local() -> R<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| Path::is_absolute(p))
        .map(|p| p.join("MatterFlow"))
        .ok_or(UpdateError)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn local_transport_errors() {
        use std::io::{Read, Write};
        let client = Client::builder().no_proxy().build().unwrap();
        for (status, bytes, out, delay) in [
            (200, 5, true, 0),
            (403, 5, false, 0),
            (404, 5, false, 0),
            (200, 16, false, 0),
            (200, 70, false, 0),
            (200, 5, false, 1200),
        ] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = Url::parse(&format!(
                "http://{}/versionall.txt",
                l.local_addr().unwrap()
            ))
            .unwrap();
            assert!(!approved(&url));
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = l.accept().unwrap();
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                assert!(
                    request.starts_with("get /versionall.txt ")
                        && !request.contains("authorization")
                        && !request.contains("cookie")
                );
                std::thread::sleep(Duration::from_millis(delay));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Test\r\nContent-Length: {bytes}\r\nConnection: close\r\n\r\n0.1.1"
                );
            });
            let received = match fetch(&client, url, 1, 64).await {
                Ok(r) => body(r, 64).await,
                Err(e) => Err(e),
            };
            assert_eq!(received.is_ok(), out);
            worker.join().unwrap();
        }
    }

    #[test]
    fn platform22_windows_only() {
        let v = windows_version(
            "\u{feff}# platforms\r\nAndroid - \"99.0.0\"\n WINDOWS - \"0.2.10\"\nmacos-\"0.0.1\"",
        );
        assert_eq!(v, Some("0.2.10"));
        assert!(parse(v.unwrap()) > parse("0.2.2"));
        for bad in [
            "android - \"9.0.1\"",
            "0.2.9",
            "windows - 0.2.9",
            "windows - \"1.0.0\"\nWindows - \"2.0.0\"",
            "windows-\"0.3.1/..\"",
            "windows-\"0.3.1\"\ninvalid",
            "windows-\"4294967296.0.1\"",
        ] {
            assert_eq!(windows_version(bad), None);
        }
        assert!(windows_version(&" ".repeat(4097)).is_none());
    }
    #[test]
    fn versions_and_assets() {
        assert!(parse("0.0.8") < parse("0.1.0\n"));
        assert!(parse("0.1.9") < parse("0.1.10\r\n"));
        // A manual beta may be ahead of the public update channel.
        let channel = parse(windows_version(include_str!("../../versionall.txt")).unwrap())
            .expect("valid update pointer");
        let installed = parse(env!("CARGO_PKG_VERSION")).expect("valid build version");
        assert!(channel <= installed);
        assert!(parse("0.1.5") < parse("0.2.0"));
        for s in [
            "0.0.8\n\n",
            "-1.0.1",
            "0.1",
            "0.1.0.1",
            " 0.1.1",
            "1.+2.3",
            "1.4294967296.0",
            "\u{feff}1.0.0",
            "1.0.1/../",
        ] {
            assert_eq!(parse(s), None)
        }
        assert_eq!(
            release("0.1.1").as_deref(),
            Some("https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.1")
        );
        assert!(filename("0.1.0").ends_with("Setup-x64.exe"));
    }
    #[test]
    fn checksum_and_redirects() {
        let line = format!("{:x}  exact.exe\n", Sha256::digest(b"abc"));
        let h = digest(&line, "exact.exe").unwrap();
        assert!(matches_hash(Sha256::new_with_prefix(b"abc"), &h));
        assert!(!matches_hash(Sha256::new_with_prefix(b"ab"), &h));
        assert!(
            digest(&line.repeat(2), "exact.exe").is_err() && digest(&line, "EXACT.exe").is_err()
        );
        for url in [
            "https://github.com.example.org",
            "http://github.com",
            "https://github.com:99",
            "https://abc@github.com",
        ] {
            assert!(!approved(&Url::parse(url).unwrap()))
        }
        assert!(approved(
            &Url::parse("https://release-assets.githubusercontent.com/file").unwrap()
        ));
    }
    // Ephemeral test key only. Never sign synthetic future versions with the shipping key.
    #[test]
    fn signed_windows_release() {
        use base64::Engine;
        let key:[u8;72]=base64::engine::general_purpose::STANDARD.decode("RUNTMSAAAAC37naF2JVn1g1OAGPBLx9asRXC7xvstgqG02383RCW+lZvmtPWDu2kTf9seERaNVoZ1m96zESOLPJXvD68fBqN").unwrap().try_into().unwrap();
        let raw = r#"{"payload":"{\"format\":1,\"platform\":\"windows-x64\",\"version\":\"2.1.0\",\"minimum\":\"0.2.2\",\"build\":17763,\"manual\":false,\"bytes\":512,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}","signature":"UWmw4E393UkEgWFwpV/bXCYMIYkwz0N+Y5lmiUb6ZRAjiiqKREQuiOPPbWl66Zw9msF6TqjdcVMNdJbeUz/wNQ=="}"#;
        let manual = r#"{"payload":"{\"format\":1,\"platform\":\"windows-x64\",\"version\":\"2.1.0\",\"minimum\":\"0.2.2\",\"build\":17763,\"manual\":true,\"bytes\":512,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}","signature":"dpepG92Tzn8UmdTqiwunos+98hB+DbNPMYEp6FsAPlunRCy6H62Ls1GGitQpscmZf5aRwKsSs4okjaKdPNhA7g=="}"#;
        let check = |m: &str, v: &str, current: &str, build: u32| {
            authenticate(m, &key, v, current, build).map(|i| i.bytes)
        };
        assert_eq!(check(raw, "2.1.0", "0.2.2", 17763), Ok(512));
        assert_eq!(check(manual, "2.1.0", "0.2.2", 22000), Err(Failure::Manual));
        assert_eq!(check(raw, "2.1.0", "0.2.2", 17000), Err(Failure::Manual));
        assert_eq!(check(raw, "2.1.0", "0.2.1", 22000), Err(Failure::Manual));
        assert_eq!(check(raw, "2.1.0", "2.1.0", 22000), Err(Failure::Untrusted));
        assert_eq!(check(raw, "2.1.0", "2.1.5", 22000), Err(Failure::Untrusted));
        assert_eq!(check(raw, "2.1.1", "0.2.2", 22000), Err(Failure::Untrusted));
        assert_eq!(
            check(&raw.replace("512", "511"), "2.1.0", "0.2.2", 22000),
            Err(Failure::Untrusted)
        );
        assert!(authenticate(raw, PIN, "2.1.0", "0.2.2", 22000).is_err());
        assert!(build_number() > 0);
    }
    #[test]
    fn signed_artifact_local() {
        let Some(dir) = std::env::var_os("MF_SIGNED_OUTPUT") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let v = env!("CARGO_PKG_VERSION");
        let r = std::fs::read_to_string(dir.join("MatterFlow-Windows.json")).unwrap();
        let i = authenticate(&r, PIN, v, "0.2.1", build_number());
        assert!(matches!(i, Err(Failure::Manual)));
        let env: Envelope = serde_json::from_str(&r).unwrap();
        let info: ReleaseInfo = serde_json::from_str(&env.payload).unwrap();
        assert_eq!(info.version, v);
        assert!(!info.manual);
        // Verify the exact signed package through the Windows client gate.
        let accepted = authenticate(&r, PIN, v, &info.minimum, info.build).unwrap();
        assert_eq!(accepted.sha256, info.sha256);
        assert!(matches!(authenticate(&r, PIN, v, v, info.build), Err(Failure::Untrusted)));
        assert!(matches!(authenticate(&r, PIN, v, "999.0.0", info.build), Err(Failure::Untrusted)));
        assert!(matches!(authenticate(&r, PIN, v, &info.minimum, info.build - 1), Err(Failure::Manual)));
        let f = lock_and_verify(&dir.join(filename(v)), &info).unwrap();
        assert_eq!(f.metadata().unwrap().len(), info.bytes);
    }
    #[tokio::test]
    async fn stream_lock_and_cleanup() {
        use std::io::{Read, Write};
        let temp = std::env::temp_dir().join(format!("mf-qa-{:032x}", rand::random::<u128>()));
        std::fs::create_dir(&temp).unwrap();
        let mut pe = vec![0u8; 70000];
        pe[..2].copy_from_slice(b"MZ");
        pe[60] = 64;
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[88..90].copy_from_slice(&[11, 1]);
        let hash = format!("{:x}", Sha256::digest(&pe));
        for mode in 0..4 {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/setup", l.local_addr().unwrap());
            let mut bytes = pe.clone();
            if mode == 1 {
                bytes[8000] ^= 1
            }
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = l.accept().unwrap();
                let mut req = [0; 4096];
                let n = stream.read(&mut req).unwrap();
                let q = String::from_utf8_lossy(&req[..n]).to_ascii_lowercase();
                assert!(!q.contains("authorization") && !q.contains("cookie"));
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .unwrap();
                if mode == 3 {
                    std::thread::sleep(Duration::from_millis(180))
                }
                if mode == 2 {
                    bytes.truncate(4500)
                }
                let _ = stream.write_all(&bytes);
            });
            let r = Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .unwrap();
            let info = ReleaseInfo {
                format: 1,
                version: "2.1.0".into(),
                minimum: "0.2.2".into(),
                platform: "windows-x64".into(),
                build: 17763,
                manual: false,
                bytes: pe.len() as u64,
                sha256: hash.clone(),
            };
            let seen = std::cell::Cell::new(0);
            let transfer = stage(r, info, temp.clone(), |n, _| seen.set(n));
            let result = tokio::time::timeout(
                Duration::from_millis(if mode == 3 { 50 } else { 5000 }),
                transfer,
            )
            .await;
            match mode {
                0 => {
                    let verified = result.unwrap().unwrap();
                    assert_eq!(seen.get(), pe.len() as u64);
                    assert!(std::fs::write(&verified.path, b"bad").is_err());
                    assert!(std::fs::remove_file(&verified.path).is_err());
                    drop(verified);
                }
                1 => assert!(matches!(result, Ok(Err(Failure::Untrusted)))),
                2 => assert!(matches!(result, Ok(Err(_)))),
                _ => assert!(result.is_err()),
            }
            worker.join().unwrap();
            assert_eq!(std::fs::read_dir(temp.join("Updates")).unwrap().count(), 0);
        }
        std::fs::remove_dir(temp.join("Updates")).unwrap();
        std::fs::remove_dir(temp).unwrap();
    }
    #[test]
    fn cancelled_file_is_removed() {
        let path = std::env::temp_dir().join(format!("mf-{}.partial", rand::random::<u128>()));
        let f = std::fs::File::create_new(&path).unwrap();
        drop(f);
        drop(Partial(path.clone()));
        assert!(!path.exists())
    }
}
