#[path = "peer_api.rs"]
mod peer_api;
use crate::model::*;
use reqwest::{Client, RequestBuilder, Response, redirect};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use url::Url;
use zeroize::Zeroizing;

#[path = "oauth.rs"]
mod oauth;
#[path = "service.rs"]
mod service;
#[path = "ktalk.rs"]
pub mod ktalk;

#[derive(Default)]
pub struct ChannelRoster {
    pub users: Vec<User>,
    pub admins: std::collections::HashSet<String>,
    pub page: usize,
    pub more: bool,
    pub incomplete: bool,
}

#[derive(Default)]
pub struct WindowPage {
    pub posts: Vec<Post>,
    pub before: Option<String>,
    pub after: Option<String>,
}
#[path = "trust.rs"]
pub(crate) mod trust;
#[path = "tls_root.rs"]
mod tls_root;
pub use tls_root::CertificateIssue;
pub type Result<T> = std::result::Result<T, Error>;
pub const PAGE: usize = 60;
#[derive(Clone, Debug, Default)]
pub struct CallSnapshot {
    pub active: bool,
    pub participants: Option<usize>,
    pub camera: Option<usize>,
    pub sharing: Option<bool>,
    pub thread: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Address,
    Policy,
    Certificate(CertificateIssue),
    TlsHandshake,
    Network,
    Timeout,
    Protocol,
    Login,
    LoginSso,
    LoginLocked,
    ClientCertificate,
    AccountInactive,
    ProxyAuth,
    ProxyIpv6,
    Mfa,
    Expired,
    Unauthorized,
    Forbidden,
    Missing,
    Rate(u64),
    Server(u16),
    Rejected(u16),
    Vault,
    DraftWrite,
    FileChanged,
    AttachmentCount(usize),
    TooLarge,
    MessageTooLong { limit: usize, excess: usize },
    LocalFile,
    Terms,
}
impl Error {
    pub fn uncertain(self) -> bool {
        matches!(
            self,
            Self::Timeout
                | Self::Network
                | Self::Protocol
                | Self::Server(_)
                | Self::Rejected(408)
                | Self::TooLarge
        )
    }
}
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if let Some(issue) = tls_root::native_issue(&e) {
            Self::Certificate(issue)
        } else if e.is_timeout() {
            Self::Timeout
        } else {
            tls_root::transport_issue(&e, e.is_connect()).unwrap_or(Self::Network)
        }
    }
}
pub fn normalize(address: &str) -> Result<String> {
    let raw = address.trim();
    if raw.is_empty()
        || raw.contains(['\\', '?', '#', '@'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::Address);
    }
    let text = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let u = Url::parse(&text).map_err(|_| Error::Address)?;
    let local = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || !(u.scheme() == "https" || (u.scheme() == "http" && local))
    {
        return Err(Error::Address);
    }
    Ok(u.as_str().trim_end_matches('/').into())
}
fn visible_profile_fields(fields: &[Value], values: &Value) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for field in fields.iter().take(128) {
        let attrs = &field["attrs"];
        if !matches!(
            attrs["visibility"].as_str(),
            None | Some("" | "always" | "when_set")
        ) || field["delete_at"].as_i64().unwrap_or_default() != 0
        {
            continue;
        }
        let title = attrs["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| field["name"].as_str());
        let (Some(key), Some(title)) = (field["id"].as_str(), title) else {
            continue;
        };
        if key.is_empty() || title.trim().is_empty() {
            continue;
        }
        let value = &values[key];
        let options = attrs["options"].as_array();
        let selection = matches!(
            field["type"].as_str(),
            Some("select" | "multiselect" | "multi_select" | "ranked" | "hierarchical")
        );
        let display = |raw: &Value| -> Option<String> {
            let v = raw.as_str()?.trim();
            if v.is_empty() {
                return None;
            }
            let text = if selection {
                options?.iter().find(|o|o["id"]==v && o["delete_at"].as_i64().unwrap_or_default()==0)?["name"].as_str()?
            } else {
                v
            };
            Some(text.chars().take(512).collect())
        };
        let text = if let Some(items) = value.as_array() {
            items
                .iter()
                .take(32)
                .filter_map(display)
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            display(value).unwrap_or_default()
        };
        if !text.trim().is_empty() {
            rows.push((
                attrs["sort_order"].as_f64().unwrap_or_default(),
                (title.trim().chars().take(96).collect(), text),
            ))
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, r)| r).collect()
}
#[test]
fn profile_fields_server_labels() {
    let fields = json!([
    {"id":"a","name":"department","attrs":{"display_name":"Департамент","sort_order":3}},
    {"id":"b","name":"location","type":"hierarchical","attrs":{"display_name":"Локация","sort_order":1,"options":[{"id":"x","name":"Город"}]}},
    {"id":"c","name":"secret","attrs":{"visibility":"hidden"}},
    {"id":"d","name":"former","delete_at":1}
    ]);
    assert_eq!(
        visible_profile_fields(
            fields.as_array().unwrap(),
            &json!({"a":"ИТ","b":"x","c":"secret","d":"deleted"})
        ),
        [
            ("Локация".into(), "Город".into()),
            ("Департамент".into(), "ИТ".into())
        ]
    );
}
#[test]
fn profile_fields_hidden_and_selected() {
    let fields = json!([
        {"id":"a","name":"Город","attrs":{"visibility":"when_set"}},
        {"id":"b","name":"Hidden","attrs":{"visibility":"hidden"}},
        {"id":"c","name":"Role","type":"multiselect","attrs":{"options":[{"id":"u","name":"Support"}]}}
    ]);
    assert_eq!(
        visible_profile_fields(
            fields.as_array().unwrap(),
            &json!({"a":"Казань","b":"private","c":["u","x"]})
        ),
        [
            ("Город".into(), "Казань".into()),
            ("Role".into(), "Support".into())
        ]
    );
}
fn id(s: &str) -> Result<&str> {
    if s.len() == 26 && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(s)
    } else {
        Err(Error::Protocol)
    }
}
#[derive(Deserialize, Serialize, Clone, PartialEq, Eq)]
pub struct Session {
    // Missing on legacy accounts. A failed handshake or an old default false
    // says nothing about an explicit refusal.
    #[serde(default)]
    pub system_only: bool,
    #[serde(default)]
    pub embedded_root: bool,
    pub base: String,
    pub user_id: String,
    token: String,
}
impl Drop for Session {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.token)
    }
}
#[derive(Clone)]
pub struct Api {
    pub system_only: bool,
    pub embedded_root: bool,
    pub base: String,
    bound_base: Arc<str>,
    permit: Option<std::sync::Weak<()>>,
    route_error: Option<Error>,
    tls_report: tls_root::Report,
    connect_failed: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) http: Arc<trust::Pool>,
    pub(crate) token: Arc<Zeroizing<String>>,
    cooldown: Arc<Mutex<Option<Instant>>>,
}
pub struct Site {
    pub base: String,
    pub version: String,
    pub password_allowed: bool,
    pub public_oauth: bool,
    pub terms: bool,
}
async fn bytes(mut r: Response, limit: usize) -> Result<Vec<u8>> {
    if r.content_length().is_some_and(|x| x > limit as u64) {
        return Err(Error::TooLarge);
    }
    let mut buf = Vec::new();
    while let Some(c) = r.chunk().await? {
        if buf.len() + c.len() > limit {
            return Err(Error::TooLarge);
        }
        buf.extend_from_slice(&c)
    }
    Ok(buf)
}
async fn decode<T: DeserializeOwned>(r: Response) -> Result<T> {
    let data = bytes(r, 16 * 1024 * 1024).await?;
    serde_json::from_slice(&data).map_err(|_| Error::Protocol)
}
pub(crate) fn check_policy(policy: &crate::policy::Policy, base: &str, embedded_root: bool) -> Result<()> {
    if !policy.allows(base) || (embedded_root && !policy.embedded_root) {
        return Err(Error::Policy);
    }
    Ok(())
}

pub fn embedded_route(base: &str) -> bool {
    tls_root::embedded_route(base)
}

impl Api {
    pub fn new(base: &str) -> Result<Self> {
        Self::scoped(base, false)
    }
    fn scoped(base: &str, requested: bool) -> Result<Self> {
        let base = normalize(base)?;
        let policy = crate::policy::Policy::read();
        check_policy(&policy, &base, false)?;
        // Preserve the saved account on a proxy configuration error. Report it
        // through ready() like a connection failure, before sending any data.
        let route_error = if base.starts_with("https://[") {
            tls_root::check_route(&base, &hyper_util::client::proxy::matcher::Matcher::from_system()).err()
        } else {
            None
        };
        let embedded_root = requested
            && base.starts_with("https://")
            && policy.embedded_root
            && tls_root::usable();
        let tls_report = tls_root::Report::default();
        let origin = base.clone();
        let report = tls_report.clone();
        let pool = trust::Pool::new(base.starts_with("https://"), move |crls| {
            let builder = Client::builder().use_rustls_tls()
                .retry(reqwest::retry::never())
                .user_agent(concat!("MatterFlow/", env!("CARGO_PKG_VERSION")))
                .redirect(redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(22))
                .http1_only();
            let builder = if embedded_root {
                tls_root::attach(builder, &origin, report.clone(), crls)?
            } else if origin.starts_with("http://") {
                builder.no_proxy()
            } else {
                trust::native(builder, crls)?
            };
            Ok(builder.build()?)
        })?;
        Ok(Self {
            bound_base: Arc::from(base.as_str()),
            permit: None,
            route_error,
            tls_report,
            connect_failed: Default::default(),
            base,
            http: Arc::new(pool),
            embedded_root,
            system_only: false,
            token: Arc::new(Zeroizing::new(String::new())),
            cooldown: Default::default(),
        })
    }
    pub async fn with_system_first<T>(
        mut self,
        system_only: bool,
        request: impl AsyncFn(&Api) -> Result<T>,
    ) -> std::result::Result<(Self, T), (Error, Option<CertificateIssue>)> {
        if self.embedded_root {
            self = self.change_trust(false).map_err(|e| (e, None))?
        }
        self.system_only = system_only;
        // Keep per-attempt state separate from other clones of this client.
        self.connect_failed = Default::default();
        self.tls_report = Default::default();
        match request(&self).await {
            Ok(t) => Ok((self, t)),
            Err(Error::Network | Error::Certificate(_)) if self.connect_failed.load(std::sync::atomic::Ordering::Relaxed) => {
                let why = *self.tls_report.lock().unwrap();
                if system_only || why != Some(CertificateIssue::Untrusted) {
                    return Err((Error::Network,why));
                }
                // Retry a read-only handshake on the real route. No password POST
                // or writes, and no separate connection around a proxy.
                let candidate = self.change_trust(true).map_err(|err| match err {
                    Error::Policy => (err, None),
                    _ => (Error::Network, why),
                })?;
                if !candidate.embedded_root { return Err((Error::Network, why)); }
                match request(&candidate).await {
                    Ok(t) => Ok((candidate,t)),
                    Err(e) => Err((e, *candidate.tls_report.lock().unwrap())),
                }
            }
            Err(e)=>Err((e,None)),
        }
    }
    pub fn system_client(&self) -> Result<Self> {
        let mut a = self.change_trust(false)?;
        a.system_only = true;
        Ok(a)
    }
    fn change_trust(&self, on: bool) -> Result<Self> {
        let mut a = Self::scoped(&self.base, on)?;
        a.token = self.token.clone();
        a.cooldown = self.cooldown.clone();
        Ok(a)
    }
    pub fn restore(s: &Session) -> Result<Self> {
        let mut api = Self::new(&s.base)?;
        api.system_only = s.system_only;
        if api.base != s.base || s.token.is_empty() {
            return Err(Error::Vault);
        }
        api.token = Arc::new(Zeroizing::new(s.token.clone()));
        Ok(api)
    }
    pub fn session(&self, user: &User) -> Session {
        Session {
            base: self.base.clone(),
            token: self.token.to_string(),
            embedded_root: self.embedded_root,
            system_only: self.system_only,
            user_id: user.id.clone(),
        }
    }
    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}/api/v4/{}", self.base, path)
    }
    pub fn scoped_to(mut self, permit: &Arc<()>) -> Self {
        self.permit = Some(Arc::downgrade(permit));
        self
    }
    pub fn ready(&self) -> Result<()> {
        if self.permit.as_ref().is_some_and(|p| p.strong_count() == 0) {
            return Err(Error::Forbidden);
        }
        if self.base != self.bound_base.as_ref() {
            return Err(Error::Address);
        }
        let policy = crate::policy::Policy::read();
        check_policy(&policy, &self.base, self.embedded_root)?;
        if let Some(error) = self.route_error {
            return Err(error);
        }
        if let Some(left) = self
            .cooldown
            .lock()
            .unwrap()
            .and_then(|d| d.checked_duration_since(Instant::now()))
        {
            return Err(Error::Rate(left.as_secs() + 1));
        }
        Ok(())
    }
    pub(crate) async fn check(&self, r: Response) -> Result<Response> {
        let code = r.status().as_u16();
        if r.status().is_success() {
            return Ok(r);
        }
        if code == 429 {
            let login = r.url().path().ends_with("/api/v4/users/login");
            let secs = r
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(30)
                .clamp(1, 86400);
            // Several requests can be in flight when the first 429 arrives.
            // A shorter Retry-After must not cancel an existing server pause.
            { let mut cooldown = self.cooldown.lock().unwrap();
            *cooldown = (*cooldown).max(Some(Instant::now() + Duration::from_secs(secs)));
            }
            if login && let Ok(obj) = decode::<Value>(r).await
                && matches!(obj["id"].as_str(),Some("api.user.check_user_login_attempts.too_many.app_error" | "api.user.check_user_login_attempts.too_many_ldap.app_error")) {
                return Err(Error::LoginLocked);
            }
            return Err(Error::Rate(secs));
        }
        let login = r.url().path().ends_with("/api/v4/users/login");
        let obj = decode::<Value>(r).await.unwrap_or_default();
        let kind = obj["id"].as_str().unwrap_or("");
        Err(match kind {
            "api.user.login.client_side_cert.certificate.app_error" if login => Error::ClientCertificate,
            "api.user.login.invalid_credentials_sso" if login => Error::LoginSso,
            "api.user.check_user_login_attempts.too_many.app_error"
            | "api.user.check_user_login_attempts.too_many_ldap.app_error" if login => Error::LoginLocked,
            "api.user.login.inactive.app_error" | "api.user.login.not_verified.app_error"
                if login => Error::AccountInactive,
            "mfa.validate_token.authenticate.app_error"
            | "api.user.check_user_mfa.bad_code.app_error" => Error::Mfa,
            "api.context.session_expired.app_error" if code == 401 => Error::Expired,
            _ if kind.contains("terms_of_service") => Error::Terms,
            _ => match code {
                401 => Error::Unauthorized,
                403 => Error::Forbidden,
                407 => Error::ProxyAuth,
                404 => Error::Missing,
                500..=599 => Error::Server(code),
                _ => Error::Rejected(code),
            },
        })
    }
    async fn request(&self, b: RequestBuilder) -> Result<Response> {
        self.ready()?;
        let b = if self.token.is_empty() {
            b
        } else {
            b.bearer_auth(self.token.as_str())
        };
        let request = b.build()?;
        if !tls_root::same_origin(&self.base, request.url()) {
            return Err(Error::Address);
        }
        let read_only = request.method() == reqwest::Method::GET;
        if !self.embedded_root { self.connect_failed.store(false, std::sync::atomic::Ordering::Relaxed); }
        let response = self.http.current()?.0.execute(request).await.map_err(|err| {
            if err.is_connect() {
                let reason = tls_root::native_issue(&err);
                if !self.embedded_root {
                    *self.tls_report.lock().unwrap() = reason;
                    self.connect_failed.store(read_only, std::sync::atomic::Ordering::Relaxed);
                }
                // A failed password POST must never trigger a second request.
                // Keep its certificate diagnosis independent of the GET retry path.
                if !read_only && let Some(issue) = reason {
                    return Error::Certificate(issue);
                }
            }
            Error::from(err)
        })?;
        self.check(response).await
    }
    async fn get<T: DeserializeOwned>(&self, p: &str) -> Result<T> {
        decode(self.request(self.http.get(self.url(p))).await?).await
    }
    async fn post<T: DeserializeOwned>(&self, p: &str, data: Value) -> Result<T> {
        decode(
            self.request(self.http.post(self.url(p)).json(&data))
                .await?,
        )
        .await
    }
    /// Same origin and bearer as v4. No plugin-provided URLs or redirects.
    pub async fn dm_receipt(&self, channel: &str, report: bool) -> Result<Option<(String, i64)>> {
        let url = format!(
            "{}/plugins/io.github.686f6c61.read-receipts/seen/{}",
            self.base,
            id(channel)?
        );
        let r = self
            .request(if report {
                self.http.post(url).json(&serde_json::json!({}))
            } else {
                self.http.get(url)
            })
            .await?;
        if report || r.status().as_u16() == 204 {
            return Ok(None);
        }
        let j: Value =
            serde_json::from_slice(&bytes(r, 4096).await?).map_err(|_| Error::Protocol)?;
        let reader = id(j["reader_id"].as_str().ok_or(Error::Protocol)?)?;
        Ok(Some((
            reader.into(),
            j["last_viewed_at"]
                .as_i64()
                .filter(|v| *v >= 0)
                .ok_or(Error::Protocol)?,
        )))
    }
    pub async fn mention_receipts(
        &self,
        posts: &[String],
        report: bool,
    ) -> Result<Vec<(String, Vec<String>)>> {
        if (report && posts.is_empty()) || posts.len() > 50 || posts.iter().any(|v| id(v).is_err())
        {
            return Err(Error::Protocol);
        }
        let base = format!(
            "{}/plugins/mention-read-receipts/api/v1/read-receipts",
            self.base
        );
        let b = if report {
            self.http
                .post(format!("{base}/mark"))
                .json(&serde_json::json!({"post_ids":posts}))
        } else {
            self.http
                .get(format!("{base}?post_ids={}", posts.join(",")))
        };
        let r = self.request(b).await?;
        if r.status().as_u16() == 204 {
            return Ok(vec![]);
        }
        let j: Value = serde_json::from_slice(&bytes(r, 2 * 1024 * 1024).await?)
            .map_err(|_| Error::Protocol)?;
        if report {
            return if j["status"] == "ok" {
                Ok(vec![])
            } else {
                Err(Error::Protocol)
            };
        }
        let receipts = j["receipts"].as_object().ok_or(Error::Protocol)?;
        Ok(posts
            .iter()
            .filter_map(|p| {
                let readers = receipts.get(p)?.as_object()?;
                Some((
                    p.clone(),
                    readers
                        .iter()
                        .filter(|(k, t)| id(k).is_ok() && t.as_i64().is_some_and(|v| v > 0))
                        .map(|(k, _)| k.clone())
                        .collect(),
                ))
            })
            .collect())
    }

    pub async fn probe(&self) -> Result<Site> {
        let ping: Value = self.get("system/ping").await?;
        if ping["status"] != "OK" {
            return Err(Error::Protocol);
        }
        let cfg: Value = self.get("config/client?format=old").await?;
        let flag = |name: &str| {
            cfg[name]
                .as_str()
                .and_then(|v| v.parse::<bool>().ok())
                .or_else(|| cfg[name].as_bool())
        };
        Ok(Site {
            base: self.base.clone(),
            version: cfg["Version"].as_str().unwrap_or_default().into(),
            public_oauth: flag("EnableOAuthServiceProvider") == Some(true),
            password_allowed: [
                "EnableSignInWithUsername",
                "EnableSignInWithEmail",
                "EnableLdap",
            ]
            .iter()
            .any(|k| flag(k) != Some(false)),
            terms: flag("EnableCustomTermsOfService") == Some(true),
        })
    }
    pub async fn login(mut self, name: &str, password: &str, mfa: &str) -> Result<(Self, User)> {
        #[derive(Serialize)]
        struct Credentials<'a> {
            login_id: &'a str,
            password: &'a str,
            token: &'a str,
        }
        let r = self
            .request(self.http.post(self.url("users/login")).json(&Credentials {
                login_id: name,
                password,
                token: mfa.trim(),
            }))
            .await
            .map_err(|e| {
                if matches!(e, Error::Unauthorized | Error::Rejected(400)) {
                    Error::Login
                } else {
                    e
                }
            })?;
        let token = r
            .headers()
            .get("token")
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.is_empty())
            .ok_or(Error::Protocol)?;
        self.token = Arc::new(Zeroizing::new(token.to_owned()));
        let verify = async {
            let profile: User = decode(r).await?;
            let me = self.me().await?;
            if me.id != profile.id {
                return Err(Error::Protocol);
            }
            Ok(me)
        }
        .await;
        match verify {
            Ok(me) => Ok((self, me)),
            Err(e) => {
                if e != Error::Expired {
                    let _ = self.logout().await;
                }
                Err(e)
            }
        }
    }
    pub async fn me(&self) -> Result<User> {
        let me: User = self.get("users/me").await?;
        id(&me.id)?;
        let cfg: Value = self.get("config/client?format=old").await?;
        if cfg["EnableCustomTermsOfService"] == "true" || cfg["EnableCustomTermsOfService"] == true
        {
            let days = cfg["CustomTermsOfServiceReAcceptancePeriod"]
                .as_str()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or_default();
            let elapsed = jiff::Timestamp::now()
                .as_millisecond()
                .saturating_sub(me.terms_of_service_create_at);
            if me.terms_of_service_id.is_empty()
                || cfg["CustomTermsOfServiceId"] != me.terms_of_service_id
                || elapsed > days.saturating_mul(86400000)
            {
                return Err(Error::Terms);
            }
        }
        Ok(me)
    }
    pub async fn logout(&self) -> Result<()> {
        self.request(self.http.post(self.url("users/logout")))
            .await?;
        Ok(())
    }
    pub async fn direct(&self, me: &str, other: &str) -> Result<Channel> {
        self.post("channels/direct", json!([id(me)?, id(other)?]))
            .await
    }
    pub async fn username(&self, name: &str) -> Result<User> {
        if name.is_empty()
            || name.len() > 128
            || name == "."
            || name == ".."
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(Error::Protocol);
        }
        self.get(&format!("users/username/{name}")).await
    }
    pub async fn people(&self, term: &str) -> Result<Vec<User>> {
        self.people_page(term).await.map(|p|p.0)
    }
    pub async fn people_page(&self,term:&str)->Result<(Vec<User>,bool)> {
        let q=term.trim().trim_start_matches('@');
        if q.is_empty(){return Ok((vec![],false))}
        let mut partial=false;
        let find =
            |term: &str| self.post::<Vec<User>>("users/search", json!({"term":term,"limit":100}));
        let mut users=Vec::new();
        let mut seen=std::collections::HashSet::new();
        let mut error=None;
        let mut success=false;
        for variant in crate::directory::mm_terms(q){
            match find(&variant).await{
                Ok(batch)=>{success=true;partial |= batch.len()>=100;
                    users.extend(batch.into_iter().filter(|u|u.contactable() && seen.insert(u.id.clone())));
                }
                Err(e)=>{error=Some(e);partial=true;break}
            }
        }
        if !success && let Some(e)=error{return Err(e)}
        if !partial && users.is_empty() && let Some(other)=swap_layout(q){
            users=find(&other).await?;partial |= users.len()>=100;
            users.retain(|u|u.contactable()&&seen.insert(u.id.clone()));
        }
        users.sort_by_cached_key(|u| (people_score(u, q), u.full_name().to_lowercase()));
        Ok((users,partial))
    }
    pub async fn teams(&self) -> Result<Vec<Team>> {
        self.get("users/me/teams").await
    }
    pub async fn channels(&self, team: &str) -> Result<Vec<Channel>> {
        if team.is_empty() {
            self.get("users/me/channels").await
        } else {
            self.get(&format!("users/me/teams/{}/channels", id(team)?))
                .await
        }
    }
    pub async fn own_membership(&self, channel: &str, user: &str) -> Result<Membership> {
        let row: Membership = self
            .get(&format!("channels/{}/members/{}", id(channel)?, id(user)?))
            .await?;
        if row.channel_id != channel || !row.valid_for(user) {
            return Err(Error::Protocol);
        }
        Ok(row)
    }
    pub async fn members(&self, team: &str) -> Result<Vec<Membership>> {
        if team.is_empty() {
            // Explicit pagination avoids the streaming NDJSON variant of this API.
            let mut rows = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for page in 0..100 {
                let batch: Vec<Membership> = self
                    .get(&format!(
                        "users/me/channel_members?page={page}&per_page=100"
                    ))
                    .await?;
                let count = batch.len();
                if batch
                    .iter()
                    .any(|m| m.channel_id.is_empty() || !seen.insert(m.channel_id.clone()))
                {
                    return Err(Error::Protocol);
                }
                rows.extend(batch);
                if count < 100 {
                    return Ok(rows);
                }
            }
            Err(Error::Protocol)
        } else {
            self.get(&format!("users/me/teams/{}/channels/members", id(team)?))
                .await
        }
    }
    pub async fn profile_fields(&self, user: &str) -> Result<Vec<(String, String)>> {
        let user = id(user)?;
        let fields: Vec<Value> = self.get("custom_profile_attributes/fields").await?;
        if fields.is_empty() {
            return Ok(vec![]);
        }
        let values: Value = self
            .get(&format!("users/{user}/custom_profile_attributes"))
            .await?;
        Ok(visible_profile_fields(&fields, &values))
    }
    pub async fn profiles(&self, ids: &[String]) -> Result<Vec<User>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        self.post("users/ids", json!(ids)).await
    }
    pub async fn view(&self, channel: &str) -> Result<()> {
        self.view_time(channel).await.map(|_| ())
    }
    pub async fn view_time(&self, channel: &str) -> Result<Option<i64>> {
        let r: Value = self
            .post(
                "channels/members/me/view",
                json!({"channel_id":id(channel)?, "collapsed_threads_supported":true}),
            )
            .await?;
        Self::read_position(&r, channel)
    }
    pub async fn read_channel_time(&self, channel: &str) -> Result<Option<i64>> {
        let r: Value = match self
            .post("channels/members/me/mark_read", json!([id(channel)?]))
            .await
        {
            Err(Error::Missing | Error::Rejected(405)) => return self.view_time(channel).await,
            other => other?,
        };
        Self::read_position(&r, channel)
    }
    fn read_position(r: &Value, channel: &str) -> Result<Option<i64>> {
        if r["status"] != "OK" {
            return Err(Error::Protocol);
        }
        // Older servers only returned status. An explicit but malformed
        // timestamp must not be interpreted as a successful legacy response.
        match r.get("last_viewed_at_times") {
            None | Some(Value::Null) => Ok(None),
            Some(times) => times[channel]
                .as_i64()
                .filter(|t| *t >= 0)
                .map(Some)
                .ok_or(Error::Protocol),
        }
    }
    pub async fn latest_visible(&self, ch: &str, collapsed: bool) -> Result<Option<Post>> {
        let mut path = format!(
            "channels/{}/posts?page=0&per_page=1&collapsedThreads={collapsed}&skipFetchThreads=true",
            id(ch)?
        );
        let mut previous = None;
        for _ in 0..8 {
            let list: PostList = self.get(&path).await?;
            let edge = list.order.last().cloned();
            if let Some(top) = list
                .ordered()
                .into_iter()
                .filter(|p| p.channel_id == ch && p.sidebar_post(collapsed))
                .max_by(|a, b| (a.create_at, &a.id).cmp(&(b.create_at, &b.id)))
            {
                return Ok(Some(top));
            }
            let Some(cursor) = edge.filter(|e| Some(e) != previous.as_ref()) else {
                return Ok(None);
            };
            path = format!(
                "channels/{}/posts?before={}&per_page={PAGE}&collapsedThreads={collapsed}&skipFetchThreads=true",
                id(ch)?,
                id(&cursor)?
            );
            previous = Some(cursor);
        }
        // A capped scan is not evidence that the conversation is empty.
        Err(Error::Protocol)
    }
    pub async fn history(&self, channel: &str, before: Option<&str>) -> Result<Vec<Post>> {
        let mut path = format!(
            "channels/{}/posts?page=0&per_page={PAGE}&skipFetchThreads=true",
            id(channel)?
        );
        if let Some(cursor) = before {
            path.push_str("&before=");
            path.push_str(id(cursor)?)
        }
        let result: PostList = self.get(&path).await?;
        Ok(result
            .ordered()
            .into_iter()
            .filter(|p| p.channel_id == channel)
            .collect())
    }
    pub async fn send(
        &self,
        channel: &str,
        message: &str,
        pending: &str,
        root: &str,
    ) -> Result<Post> {
        self.post_with_file(channel, message, pending, root, None)
            .await
    }
    pub async fn upload(&self, ch: &str, name: &str, bytes: Vec<u8>) -> Result<String> {
        let cfg: Value = self.get("config/client?format=old").await?;
        if cfg["EnableFileAttachments"] == "false" || cfg["EnableFileAttachments"] == false {
            return Err(Error::Forbidden);
        }
        if let Some(max) = cfg["MaxFileSize"]
            .as_str()
            .and_then(|v| v.parse::<usize>().ok())
            .or_else(|| cfg["MaxFileSize"].as_u64().map(|n| n as usize))
            && bytes.len() > max
        {
            return Err(Error::TooLarge);
        }
        let form = reqwest::multipart::Form::new()
            .text("channel_id", id(ch)?.to_owned())
            .part(
                "files",
                reqwest::multipart::Part::bytes(bytes).file_name(name.to_owned()),
            );
        let r = self
            .request(
                self.http
                    .post(self.url("files"))
                    .multipart(form)
                    .timeout(Duration::from_secs(90)),
            )
            .await?;
        #[derive(Deserialize)]
        struct Uploaded {
            file_infos: Vec<FileInfo>,
        }
        let info = decode::<Uploaded>(r)
            .await?
            .file_infos
            .into_iter()
            .next()
            .ok_or(Error::Protocol)?;
        Ok(id(&info.id)?.to_owned())
    }
    pub async fn download(&self, file: &str) -> Result<Vec<u8>> {
        let r = self
            .request(
                self.http
                    .get(self.url(&format!("files/{}", id(file)?)))
                    .timeout(Duration::from_secs(90)),
            )
            .await?;
        bytes(r, crate::files::SIZE).await
    }
    pub async fn post_with_file(
        &self,
        channel: &str,
        message: &str,
        pending: &str,
        root: &str,
        file: Option<&str>,
    ) -> Result<Post> {
        let mut data =
            json!({"channel_id":id(channel)?,"message":message,"pending_post_id":pending});
        if let Some(f) = file {
            data["file_ids"] = json!([id(f)?]);
        }
        if !root.is_empty() {
            data["root_id"] = json!(id(root)?)
        }
        let post: Post = self.post("posts", data).await?;
        if post.channel_id != channel || id(&post.id).is_err() {
            return Err(Error::Protocol);
        }
        Ok(post)
    }
    pub async fn edit(&self, post: &str, message: &str) -> Result<Post> {
        let r = self
            .request(
                self.http
                    .put(self.url(&format!("posts/{}/patch", id(post)?)))
                    .json(&json!({"message":message})),
            )
            .await?;
        decode(r).await
    }
    pub async fn delete(&self, post: &str) -> Result<()> {
        self.request(self.http.delete(self.url(&format!("posts/{}", id(post)?))))
            .await?;
        Ok(())
    }
    pub async fn react(&self, user: &str, post: &str, emoji: &str, remove: bool) -> Result<()> {
        if emoji.is_empty()
            || emoji.len() > 128
            || !emoji
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b))
        {
            return Err(Error::Protocol);
        }
        if remove {
            self.request(self.http.delete(self.url(&format!(
                "users/{}/posts/{}/reactions/{emoji}",
                id(user)?,
                id(post)?
            ))))
            .await?;
        } else {
            self.post::<Value>(
                "reactions",
                json!({"user_id":id(user)?,"post_id":id(post)?,"emoji_name":emoji}),
            )
            .await?;
        }
        Ok(())
    }
    pub async fn thread(&self, post: &str) -> Result<Vec<Post>> {
        let list: PostList = self.get(&format!("posts/{}/thread", id(post)?)).await?;
        Ok(list.ordered())
    }
    pub async fn search(&self, team: &str, terms: &str) -> Result<Vec<Post>> {
        Ok(self.search_page(team, terms, 0).await?.0)
    }
    pub async fn search_page(
        &self,
        team: &str,
        terms: &str,
        page: usize,
    ) -> Result<(Vec<Post>, bool)> {
        let path = if team.is_empty() {
            "posts/search".into()
        } else {
            format!("teams/{}/posts/search", id(team)?)
        };
        let list: PostList = self
            .post(
                &path,
                json!({"terms":terms,"is_or_search":false,"page":page,"per_page":PAGE}),
            )
            .await?;
        let more = list.has_next.unwrap_or(false);
        Ok((list.ordered(), more))
    }
}
