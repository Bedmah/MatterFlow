pub fn local() -> Result<std::path::PathBuf, ()> {
    std::env::home_dir()
        .filter(|p| p.is_absolute())
        .map(|p| p.join("Library/Application Support/MatterFlow"))
        .ok_or(())
}
use crate::policy::Policy;
use reqwest::Client;
use std::time::Duration;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    Offline,
    Missing,
    Invalid,
    Disabled,
    Stale,
}
pub const INSTALLED: &str = env!("MF_VERSION");
const API: &str = "https://api.github.com/repos/Bedmah/MatterFlow/releases/tags";
pub const PROJECT: &str = "https://github.com/Bedmah/MatterFlow";
const HEAD: &str = "https://api.github.com/repos/Bedmah/MatterFlow/commits/main";
const RAW: &str = "https://raw.githubusercontent.com/Bedmah/MatterFlow";
type R<T> = Result<T, UpdateError>;
const POINTER: &str = "https://raw.githubusercontent.com/Bedmah/MatterFlow/main/versionall.txt";
const POINTER_API: &str =
    "https://api.github.com/repos/Bedmah/MatterFlow/contents/versionall.txt?ref=main";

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
pub fn macos_version(raw: &str) -> Option<&str> {
    if raw.len() > POINTER_LIMIT {
        return None;
    }
    let mut keys = std::collections::HashSet::new();
    let mut macos = None;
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
        if key == "macos" {
            macos = Some(v)
        }
        if !keys.insert(key) {
            return None;
        }
    }
    macos
}

pub fn newer(v: &str, current: &str) -> bool {
    matches!((parse(v),parse(current)),(Some(a),Some(b)) if a>b && v.trim()==v)
}

#[derive(Clone, Debug)]
pub struct Published {
    pub version: String,
    pub notes: String,
    pub asset: bool,
}

impl Published {
    pub fn download(&self) -> Option<String> {
        let v = &self.version;
        if !self.asset || !newer(v, INSTALLED) {
            return None;
        }
        Some(format!(
            "{PROJECT}/releases/download/macos-v{v}/MatterFlow-{v}-universal.pkg"
        ))
    }
}

fn allowed() -> R<()> {
    Policy::read()
        .updates
        .then_some(())
        .ok_or(UpdateError::Disabled)
}
fn client() -> R<Client> {
    allowed()?;
    Client::builder()
        .user_agent("MatterFlow-Updates")
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| UpdateError::Offline)
}

// Only fixed public GitHub endpoints. Never reuse chat credentials or account TLS settings.
async fn read(c: &Client, url: &str, max: usize) -> R<String> {
    allowed()?;
    let accept = match url {
        POINTER_API => "application/vnd.github.raw+json",
        HEAD => "application/vnd.github.sha",
        _ if url.starts_with(RAW) => "text/plain",
        _ => "application/vnd.github+json",
    };
    let mut request = c.get(url);
    // Branch URLs can be cached even with no-cache. Immutable files need no nonce.
    if matches!(url, HEAD | POINTER_API | POINTER) {
        request = request.query(&[("check", jiff::Timestamp::now().as_millisecond())]);
    }
    let mut r = request
        .header("Accept", accept)
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|_| UpdateError::Offline)?;
    match r.status().as_u16() {
        200 => (),
        404 => return Err(UpdateError::Missing),
        _ => return Err(UpdateError::Offline),
    }
    if r.content_length().is_some_and(|n| n > max as u64) {
        return Err(UpdateError::Invalid);
    }
    let mut data = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| UpdateError::Offline)? {
        if chunk.len() > max - data.len() {
            return Err(UpdateError::Invalid);
        }
        data.extend_from_slice(&chunk);
    }
    String::from_utf8(data).map_err(|_| UpdateError::Invalid)
}

fn resolve(manifest: &str, previous: &str, backup: bool) -> R<String> {
    let v = macos_version(manifest).ok_or(UpdateError::Invalid)?;
    if backup && newer(previous, v) {
        return Err(UpdateError::Stale);
    }
    Ok(v.to_owned())
}

fn release_info(version: String, json: &str) -> Published {
    let mut result = Published {
        version,
        notes: String::new(),
        asset: false,
    };
    let Ok(data) = serde_json::from_str::<serde_json::Value>(json) else {
        return result;
    };
    let v = &result.version;
    let file = format!("MatterFlow-{v}-universal.pkg");
    if data["tag_name"] == format!("macos-v{v}")
        && data["draft"] == false
        && data["prerelease"].is_boolean()
        && data["assets"].as_array().is_some_and(|assets| {
            assets.iter().any(|a| {
                a["name"] == file && a["state"] == "uploaded" && a["size"].as_u64().unwrap_or(0) > 0
            })
        })
    {
        result.asset = true;
        result.notes = data["body"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(500)
            .collect();
    }
    result
}

fn pinned_url(sha: &str) -> R<String> {
    let sha = sha.trim();
    if sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(UpdateError::Invalid);
    }
    Ok(format!("{RAW}/{sha}/versionall.txt"))
}

async fn latest(c: &Client, previous: &str) -> R<String> {
    // Resolve main once, then read the exact commit instead of a cached branch response.
    let pinned = async {
        let sha = read(c, HEAD, 128).await?;
        read(c, &pinned_url(&sha)?, POINTER_LIMIT).await
    }
    .await;
    match pinned {
        Ok(text) => return resolve(&text, previous, false),
        Err(UpdateError::Disabled) => return Err(UpdateError::Disabled),
        Err(_) => {}
    }
    match read(c, POINTER_API, POINTER_LIMIT).await {
        Ok(text) => resolve(&text, previous, true),
        Err(UpdateError::Offline) => {
            resolve(&read(c, POINTER, POINTER_LIMIT).await?, previous, true)
        }
        Err(e) => Err(e),
    }
}

pub async fn check(previous: &str) -> R<Published> {
    let c = client()?;
    let version = latest(&c, previous).await?;
    let json = if newer(&version, INSTALLED) {
        read(&c, &format!("{API}/macos-v{version}"), 128 * 1024)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    allowed()?;
    Ok(release_info(version, &json))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pinned_commit_and_project() {
        let sha = "a".repeat(40);
        assert_eq!(
            pinned_url(&sha).unwrap(),
            format!("{RAW}/{sha}/versionall.txt")
        );
        assert!(pinned_url("main").is_err());
        assert!(pinned_url(&"/".repeat(40)).is_err());
        assert_eq!(PROJECT, "https://github.com/Bedmah/MatterFlow");
    }
    #[test]
    fn mac_manifest() {
        assert!(parse(INSTALLED).is_some());
        assert!(macos_version(include_str!("../../versionall.txt")).is_some());
        let manifest =
            "\u{feff}# platforms\r\nAndroid - \"99.0.0\"\n WINDOWS - \"0.2.10\"\nMacOS-\"0.0.9\"";
        assert_eq!(resolve(manifest, "0.0.10", true), Err(UpdateError::Stale));
        assert_eq!(resolve(manifest, "0.0.10", false).unwrap(), "0.0.9");
        assert!(!newer("0.0.01", "0.0.1"));
        for bad in [
            "windows-\"1.1.1\"",
            "macos-\"0.0.2\"\nMACOS-\"1.2.3\"",
            "macos-\"1.0.0-beta\"",
            "macos-\"1.2.3/evil\"",
        ] {
            assert!(macos_version(bad).is_none());
        }
        assert!(macos_version(&format!("{manifest}{}", " ".repeat(4096))).is_none());
    }
    #[test]
    fn only_mac_assets() {
        let mut j = serde_json::json!({"tag_name":"macos-v9.0.0","draft":false,"prerelease":false,"body":"Notes",
            "assets":[{"name":"MatterFlow-9.0.0-universal.pkg","size":100,"state":"uploaded","browser_download_url":"https://example.test"}]});
        let info = |j: &serde_json::Value| release_info("9.0.0".into(), &j.to_string());
        assert_eq!(
            info(&j).download().unwrap(),
            format!("{PROJECT}/releases/download/macos-v9.0.0/MatterFlow-9.0.0-universal.pkg")
        );
        j["prerelease"] = true.into();
        assert!(info(&j).download().is_some());
        j["draft"] = true.into();
        assert!(info(&j).download().is_none());
        j["draft"] = false.into();
        j["assets"][0]["name"] = "MatterFlow-9.0.0.apk".into();
        assert!(info(&j).download().is_none());
    }
    #[tokio::test]
    #[ignore = "contacts public GitHub"]
    async fn live_mac_check() {
        let result = check("").await.unwrap();
        println!("Installed macOS {INSTALLED}, published {}", result.version);
    }
}
