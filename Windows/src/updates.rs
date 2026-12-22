//! Public downloads only. No account data, no shared HTTP state, no executable launch.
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
const POINTER: &str = "https://raw.githubusercontent.com/Bedmah/MatterFlow/main/version.txt";
const REPOSITORY: &str = "https://github.com/Bedmah/MatterFlow";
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
pub fn filename(v: &str) -> String {
    format!("MatterFlow-{v}-Setup-x64.exe")
}
pub fn release(v: &str) -> Option<String> {
    // The version pointer can be newer than the latest published tag.
    parse(v).map(|_| REPOSITORY.to_owned())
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
    let r = c
        .get(u)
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
    let raw = small(&c, POINTER, 64).await?;
    if parse(&raw).ok_or(UpdateError)? <= parse(env!("CARGO_PKG_VERSION")).ok_or(UpdateError)? {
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
// No publisher pin is available in this unsigned beta. Reject any PE
// certificate table instead of representing unknown signatures as trusted.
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
    header.get(start..start + 8) == Some(&[0; 8])
}
struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
pub async fn download(v: &str) -> R<PathBuf> {
    if parse(v).ok_or(UpdateError)? <= parse(env!("CARGO_PKG_VERSION")).ok_or(UpdateError)? {
        return Err(UpdateError);
    }
    let c = client()?;
    let url = format!("{RELEASES}/download/v{v}");
    let name = filename(v);
    let expected = digest(
        &small(&c, &format!("{url}/SHA256SUMS.txt"), 8192).await?,
        &name,
    )?;
    const MAX: usize = 256 * 1024 * 1024;
    let mut r = response(&c, &format!("{url}/{name}"), 180, MAX).await?;
    let size = r.content_length();
    let parent = local()?.join("Updates");
    std::fs::create_dir_all(&parent).map_err(|_| UpdateError)?;
    let dir = parent.join(format!("{:032x}", rand::random::<u128>()));
    std::fs::create_dir(&dir).map_err(|_| UpdateError)?;
    let part = Partial(dir.join("download.partial"));
    let file = dir.join(name);
    let mut out = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&part.0)
        .await
        .map_err(|_| UpdateError)?;
    let mut count = 0;
    let mut hasher = Sha256::new();
    let mut header = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| UpdateError)? {
        count += chunk.len();
        if count > MAX {
            return Err(UpdateError);
        }
        let n = chunk.len().min(4096 - header.len());
        header.extend_from_slice(&chunk[..n]);
        hasher.update(&chunk);
        out.write_all(&chunk).await.map_err(|_| UpdateError)?;
    }
    out.sync_all().await.map_err(|_| UpdateError)?;
    drop(out);
    allowed()?;
    if size.is_some_and(|n| n != count as u64)
        || !acceptable_header(&header)
        || !matches_hash(hasher, &expected)
    {
        return Err(UpdateError);
    }
    std::fs::rename(&part.0, &file).map_err(|_| UpdateError)?;
    Ok(file)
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
            let url =
                Url::parse(&format!("http://{}/version.txt", l.local_addr().unwrap())).unwrap();
            assert!(!approved(&url));
            let worker = std::thread::spawn(move || {
                let (mut stream, _) = l.accept().unwrap();
                let mut buf = [0; 4096];
                let n = stream.read(&mut buf).unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                assert!(
                    request.starts_with("get /version.txt ")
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
    fn versions_and_assets() {
        assert!(parse("0.0.8") < parse("0.1.0\n"));
        assert!(parse("0.1.9") < parse("0.1.10\r\n"));
        // A manual beta may be ahead of the public update channel.
        let channel = parse(include_str!("../../version.txt")).expect("valid update pointer");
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
            Some("https://github.com/Bedmah/MatterFlow")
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
    #[test]
    fn cancelled_file_is_removed() {
        let path = std::env::temp_dir().join(format!("mf-{}.partial", rand::random::<u128>()));
        let f = std::fs::File::create_new(&path).unwrap();
        drop(f);
        drop(Partial(path.clone()));
        assert!(!path.exists())
    }
}
