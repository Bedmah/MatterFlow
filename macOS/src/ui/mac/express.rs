use eframe::egui::Context;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_void},
    path::PathBuf,
    time::{Duration, Instant},
};
type Raw = *mut c_void;
unsafe extern "C" {
    fn mf_activate(v: Raw);
    fn mf_find(s: *const c_char) -> Raw;
    fn mf_strip(v: Raw, height: i32) -> bool;
    fn mf_drag(v: Raw) -> bool;
    fn mf_web(
        url: *const c_char,
        origins: *const c_char,
        script: *const c_char,
        id: *const u8,
        clear: bool,
    ) -> Raw;
    fn mf_web_event(v: Raw, buf: *mut u8, len: usize) -> bool;
    fn mf_web_close(v: Raw);
    fn mf_web_show(
        v: Raw,
        parent: Raw,
        top: i32,
        show: bool,
        detach: bool,
        zoom: i32,
        title: *const c_char,
        rect: *mut i32,
        max: *mut bool,
    );
    fn mf_web_host(v: Raw) -> Raw;
    fn mf_web_focus(v: Raw);
    fn mf_web_permission(v: Raw, i: i32, answer: i32);
    fn mf_web_click(v: Raw, id: *const c_char);
}
pub(super) mod platform {
    use super::*;
    pub fn activate(v: Raw) {
        if !v.is_null() {
            unsafe { mf_activate(v) }
        }
    }
    pub fn account_host(title: &str) -> Option<Raw> {
        let v = unsafe { mf_find(CString::new(title).ok()?.as_ptr()) };
        (!v.is_null()).then_some(v)
    }
    pub fn over_strip(v: Raw, height: i32) -> bool {
        unsafe { mf_strip(v, height) }
    }
    pub fn drag(target: Option<Raw>) -> bool {
        target.is_some_and(|v| unsafe { mf_drag(v) })
    }
    pub fn valid(r: [i32; 4]) -> bool {
        r[2] >= 200 && r[3] >= 160 && r[2] <= 12000 && r[3] <= 12000
    }
}
#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct Notice {
    pub title: String,
    pub text: String,
    pub silent: bool,
    pub tag: String,
    pub(super) id: String,
    #[serde(skip)]
    owner: std::rc::Weak<Web>,
}
impl Notice {
    pub fn cancelled(&self) -> bool {
        self.owner.strong_count() == 0
    }
    pub fn click(&self) {
        if let Some(v) = self.owner.upgrade()
            && let Ok(id) = CString::new(self.id.as_str())
        {
            unsafe { mf_web_click(v.0, id.as_ptr()) }
        }
    }
}
struct Web(Raw);
impl Drop for Web {
    fn drop(&mut self) {
        unsafe { mf_web_close(self.0) }
    }
}
fn parse_url(input: &str, lab: bool, config: bool) -> Option<url::Url> {
    if input.len() > 8192 || input.contains(['\\', '\0']) || input.chars().any(|c| c.is_control()) {
        return None;
    }
    let u = url::Url::parse(input).ok()?;
    if !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
        || config && (u.fragment().is_some() || u.query().is_some())
    {
        return None;
    }
    if lab {
        #[cfg(not(any(test, feature = "lab")))]
        return None;
        #[cfg(any(test, feature = "lab"))]
        if u.origin().ascii_serialization() != "http://127.0.0.1:18073" {
            return None;
        }
    } else if u.scheme() != "https" {
        return None;
    }
    Some(u)
}
pub fn canonical(input: &str, lab: bool) -> Option<String> {
    parse_url(input.trim(), lab, true).map(String::from)
}
pub fn trusted_origins(s: &str) -> Option<Vec<String>> {
    if s.len() > 2048 {
        return None;
    }
    s.split_whitespace()
        .map(|origin| {
            let u = parse_url(origin, false, true)?;
            (u.path() == "/").then(|| u.origin().ascii_serialization())
        })
        .collect()
}
fn account_route(uri: &str) -> Option<Phase> {
    let url = url::Url::parse(uri).ok()?;
    let mut route = None;
    for part in [url.path(), url.fragment().unwrap_or("")] {
        match part.split('?').next().unwrap_or("").trim_matches('/') {
            "logout" | "session-expired" => return Some(Phase::Expired),
            "login" | "sign-in" | "signin" | "auth/login" => route = Some(Phase::Login),
            _ => {}
        }
    }
    route
}
// Only the lifecycle signals published in ExpressApp/express-widget. No DOM,
// storage, message body, cookie or network inspection. Nothing is sent back.
fn listener(origin: &str) -> String {
    let js = r#"(()=>{
        if (window!==window.top || location.origin!==ORIGIN) return;
        let ticket;
        const visibility=()=>window.webkit.messageHandlers.mf.postMessage(document.hidden?'mf:hidden':'mf:visible');
        document.addEventListener('visibilitychange',visibility);visibility();
const reportSize=()=>{clearTimeout(ticket);ticket=setTimeout(()=>window.webkit.messageHandlers.mf.postMessage("mf:size:"+[innerWidth,innerHeight,Math.round(devicePixelRatio*100)].join(",")),120)};
window.addEventListener("resize", reportSize);reportSize();
window.addEventListener('message', e=>{
            if(e.source!==window || e.origin!==location.origin || !e.data) return;
            const {type,payload}=e.data;
            if(type==='login'||(type==='appLoaded'&&payload===true)) window.webkit.messageHandlers.mf.postMessage('mf:login');
            if(type==='logout') window.webkit.messageHandlers.mf.postMessage('mf:logout');
            if(type==='appLoaded'&&payload===false) window.webkit.messageHandlers.mf.postMessage('mf:login-required');
            if(type==='unreadChatsCounter'&&Number.isSafeInteger(payload?.counter)&&payload.counter>=0)
                window.webkit.messageHandlers.mf.postMessage('mf:unread:'+payload.counter);
        });
    })();"#;
    js.replace("ORIGIN", &serde_json::to_string(origin).unwrap_or_default())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccessProblem { Certificate, Client, Denied, Proxy, SignIn }
impl AccessProblem {
    pub fn hint(self, en: bool) -> &'static str {
        let (ru,eng) = match self {
            Self::Certificate => ("Проверьте адрес сервера, дату и доверие к сертификату в macOS.", "Check the server address, date and certificate trust in macOS."),
            Self::Client => ("Сервер требует клиентский сертификат. Проверьте Связку ключей.", "Check your client certificate in Keychain."),
            Self::Denied => ("Сервер запретил доступ. Проверьте права и подключение к сети организации.", "Check your access and connection to the organization's network."),
            Self::Proxy => ("Требуется авторизация на прокси. Проверьте сетевые настройки macOS.", "Proxy authentication required. Check network settings in macOS."),
            Self::SignIn => ("Сервер отклонил вход. Проверьте адрес и настройки единого входа.", "Sign-in rejected. Check your server address and SSO settings."),
        };
        if en { eng } else { ru }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    #[default]
    Off,
    Starting,
    Restoring,
    Unknown,
    Login,
    Ready,
    Access(AccessProblem),
    Offline,
    Expired,
    Unavailable,
    Failed,
    Blocked,
    Clearing,
    Cleared,
}
impl Phase {
    pub fn label(self, en: bool) -> &'static str {
        let (ru, eng) = match self {
            Self::Off => ("Отключён", "Off"),
            Self::Starting => ("Подключение…", "Connecting…"),
            Self::Restoring => ("Восстановление соединения…", "Reconnecting…"),
            Self::Unknown => (
                "Страница активна · вход не подтверждён",
                "Site open · session unconfirmed",
            ),
            Self::Login => ("Ожидается вход", "Sign in required"),
            Self::Ready => ("Авторизован", "Signed in"),
            Self::Access(_) => ("Нет доступа", "Access unavailable"),
            Self::Offline => ("Нет соединения", "Connection lost"),
            Self::Expired => (
                "Сессия истекла · войдите снова",
                "Session expired · sign in again",
            ),
            Self::Unavailable => ("WebKit недоступен", "WebKit unavailable"),
            Self::Failed => ("Ошибка WebKit", "WebKit error"),
            Self::Blocked => ("Переход заблокирован", "Navigation blocked"),
            Self::Clearing => ("Очистка данных…", "Clearing data…"),
            Self::Cleared => ("Локальные данные очищены", "Local data removed"),
        };
        if en { eng } else { ru }
    }
}
#[derive(Default)]
pub struct Express {
    pending_permissions: VecDeque<usize>,
    run: Option<std::rc::Rc<Web>>,

    pub phase: Phase,
    pub signed: bool,
    awaiting_login: bool,
    hidden_login: Option<Instant>,
    pub resume_visible: bool,
    pub warning: Option<AccessProblem>,

    pub unread: Option<u32>,
    pub activity: bool,
    pub hosted_notifications: bool,
    pub requested: Option<usize>,
    pub site_visible: Option<bool>,
    pub loaded: bool,
    pub login_route: bool,
    pub title: String,
    pub instance: u64,
    pub last_notice: Option<(i64, usize)>,
    pub received: u64,
    pub queued: u64,
    pub accepted: u64,
    pub displayed: u64,
    pub clicked: u64,
    pub permission_checked: bool,
    pub detach_closed: bool,
    pub notices: VecDeque<Notice>,
    pub(super) closed_notices: VecDeque<String>,
    pub revision: u64,
    pub shown: bool,
    pub lab: bool,
    pub root: PathBuf,
    pub next_retry: Option<Instant>,
    pub zoom: i32,
    pub toggle: bool,
    pub drop_test: bool,
    pub permission_error: bool,
    pub decisions: [Option<bool>; 5],
    pub allow_notifications: bool,
}
impl Express {
    pub fn new(lab: bool) -> Self {
        Self {
            lab,
            zoom: 100,
            root: matterflow::updates::local().unwrap_or_default(),
            ..Default::default()
        }
    }
    pub fn windows(&self) -> usize {
        self.active() as usize
    }
    pub fn active(&self) -> bool {
        self.run.is_some()
    }
    pub fn focus(&mut self) {
        if let Some(v) = &self.run {
            unsafe { mf_web_focus(v.0) }
        }
    }
    pub fn host(&self) -> Option<Raw> {
        let v = unsafe { mf_web_host(self.run.as_ref()?.0) };
        (!v.is_null()).then_some(v)
    }
    pub fn permission(&self) -> Option<usize> {
        self.pending_permissions.front().copied()
    }
    fn queue_permission(&mut self, index: usize) {
        if matches!(self.decisions.get(index), Some(None))
            && !self.pending_permissions.contains(&index)
        {
            self.pending_permissions.push_back(index);
        }
    }
    pub fn answer(&mut self, choice: Option<bool>) {
        if let Some(i) = self.permission() {
            self.change_permission(i, choice)
        }
    }
    pub fn change_permission(&mut self, index: usize, choice: Option<bool>) {
        if let Some(v) = &self.run
            && index < 5
        {
            self.pending_permissions.retain(|i| *i != index);
            self.decisions[index] = choice;
            unsafe { mf_web_permission(v.0, index as i32, choice.map_or(-1, i32::from)) }
        }
    }
    pub fn stats(&self) -> String {
        format!("WebKit · {:?} · {}%", self.phase, self.zoom)
    }
    pub fn stop(&mut self, phase: Phase) {
        self.hidden_login = None;
        self.resume_visible = false;
        self.awaiting_login = false;
        self.login_route = false;
        self.last_notice = None;
        self.warning = if let Phase::Access(cause) = phase { Some(cause) } else { None };
        self.run = None;
        self.phase = phase;
        self.signed = false;
        self.loaded = false;
        self.shown = false;
        self.unread = None;
        self.activity = false;
        self.next_retry = None;
        self.notices.clear();
        self.closed_notices.clear();
        self.pending_permissions.clear();
        self.revision += 1;
        self.decisions = [None; 5];
        self.site_visible = None;
    }
    pub fn keep_login(&mut self, ctx: &Context, visible: bool, permitted: bool) -> bool {
        if visible
            || !permitted
            || !self.active()
            || self.phase == Phase::Clearing
            || !(matches!(
                self.phase,
                Phase::Login | Phase::Starting | Phase::Restoring
            ) || self.windows() > 1)
        {
            self.hidden_login = None;
            return false;
        }
        let deadline = *self
            .hidden_login
            .get_or_insert_with(|| Instant::now() + Duration::from_secs(300));
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(wait);
            true
        } else {
            false
        }
    }
    fn require_login(&mut self, logout: bool) {
        self.phase = if logout || self.signed || self.phase == Phase::Expired {
            Phase::Expired
        } else {
            Phase::Login
        };
        self.signed = false;
        self.awaiting_login = true;
        self.login_route = !logout;
        self.unread = None;
        self.activity = false;
        self.last_notice = None;
        self.new_document();
    }
    fn new_document(&mut self) {
        // An old banner cannot click through to a different document.
        self.revision = self.revision.wrapping_add(1);
        self.notices.clear();
        self.closed_notices.clear();
        self.pending_permissions.clear();
    }
    fn page_loaded(&mut self, url: &str) {
        self.next_retry = None;
        self.loaded = true;
        let route = account_route(url);
        self.login_route = route == Some(Phase::Login);
        if self.login_route || route == Some(Phase::Expired) {
            // Both routes can replace the session without a widget event.
            self.require_login(!self.login_route);
            return;
        }
        self.phase = if self.awaiting_login && self.phase == Phase::Expired {
            Phase::Expired
        } else if self.awaiting_login {
            Phase::Login
        } else if self.signed {
            Phase::Ready
        } else {
            Phase::Unknown
        };
    }
    fn logged_in(&mut self) {
        self.awaiting_login = false;
        self.login_route = false;
        self.signed = true;
        self.warning = None;
        self.phase = Phase::Ready;
    }
    fn count(&mut self, n: u32) {
        if !self.awaiting_login {
            self.unread = Some(n);
            self.activity = n > 0;
        }
    }
    fn enqueue(&mut self, notice: Notice) {
        if self.awaiting_login || !self.allow_notifications || self.decisions[0] != Some(true) {
            return;
        }
        if !self.shown {
            self.activity = true;
        }
        if !notice.tag.is_empty() {
            self.notices.retain(|other| other.tag != notice.tag);
        }
        if self.notices.len() >= 12 {
            self.notices.pop_front();
        }
        self.notices.push_back(notice);
    }
    pub fn start(&mut self, ctx: &Context, url: &str, trusted: &str, clear: bool, restore: bool) {
        self.stop(Phase::Unavailable);

        let Some(url) = parse_url(url, self.lab, true) else {
            self.phase = Phase::Blocked;
            return;
        };
        let Some(trusted) = trusted_origins(trusted) else {
            self.phase = Phase::Blocked;
            return;
        };
        if !self.root.is_absolute() {
            return;
        }
        let policy = matterflow::policy::Policy::read();
        if !policy.allows(url.as_str()) || trusted.iter().any(|x| !policy.trusts(x)) {
            self.phase = Phase::Blocked;
            return;
        }
        let origin = url.origin().ascii_serialization();
        let id = Sha256::digest(format!("{}:{}", self.instance, url.as_str()));
        let allowed = CString::new(
            std::iter::once(origin.clone())
                .chain(trusted)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let js = CString::new(listener(&origin)).unwrap();
        let h = unsafe {
            mf_web(
                CString::new(url.as_str()).unwrap().as_ptr(),
                allowed.as_ptr(),
                js.as_ptr(),
                id.as_ptr(),
                clear,
            )
        };
        if h.is_null() {
            return;
        }
        self.run = Some(std::rc::Rc::new(Web(h)));
        self.hosted_notifications = true;
        self.permission_checked = true;
        self.phase = if clear {
            Phase::Clearing
        } else if restore {
            Phase::Restoring
        } else {
            Phase::Starting
        };
        ctx.request_repaint();
    }
    pub fn pump(&mut self, ctx: &Context, _parent: Raw, shortcuts: usize) {
        let Some(v) = self.run.clone() else { return };
        let mut buf = [0; 16384];
        while unsafe { mf_web_event(v.0, buf.as_mut_ptr(), buf.len()) } {
            let Some(s) = CStr::from_bytes_until_nul(&buf).ok().and_then(|v|v.to_str().ok()) else {
                continue;
            };
            match s {
                "detach" => self.toggle = true,
                "plus" => self.zoom = (self.zoom + 10).min(200),
                "minus" => self.zoom = (self.zoom - 10).max(50),
                "reset" => self.zoom = 100,
                key if key.starts_with("key:") => {
                    self.requested = key[4..].parse::<usize>().ok().filter(|i| *i < shortcuts)
                }
                "cleared" => {
                    self.stop(Phase::Cleared);
                    return;
                }
                "closed" => self.detach_closed = true,
                "document" => self.new_document(),
                "terminated" => {
                    self.new_document();
                    self.phase=Phase::Failed;
                    self.next_retry=Some(Instant::now()+std::time::Duration::from_secs(5));
                }
                "offline" => {
                    self.phase = Phase::Offline;
                    self.next_retry = Some(Instant::now() + std::time::Duration::from_secs(30));
                }
                "blocked" => self.phase = Phase::Blocked,
                "mf:visible" => self.site_visible = Some(true),
                "mf:hidden" => self.site_visible = Some(false),
                "mf:discard-ask" => self.pending_permissions.retain(|i| *i != 0),
                "mf:login" => self.logged_in(),
                "mf:logout" | "mf:login-required" => self.require_login(s == "mf:logout"),
                code if code.starts_with("access:") => {
                    let cause = match code {
                        "access:client" => AccessProblem::Client,
                        "access:403" => AccessProblem::Denied,
                        "access:407" => AccessProblem::Proxy,
                        "access:401" => AccessProblem::SignIn,
                        _ => AccessProblem::Certificate,
                    };
                    self.stop(Phase::Access(cause));
                    ctx.request_repaint();
                    return;
                }
                _ => {
                    if let Some(url) = s.strip_prefix("loaded:") {
                        self.page_loaded(url);
                    }
                    if let Some(n) = s
                        .strip_prefix("mf:unread:")
                        .and_then(|v| v.parse::<u32>().ok())
                    {
                        self.count(n);
                    }
                    if let Some(i) = s
                        .strip_prefix("ask:")
                        .and_then(|v| v.parse::<usize>().ok())
                        .filter(|v| *v < 5)
                    {
                        self.queue_permission(i);
                    }
                    if let Some(id) = s.strip_prefix("mf:close:")
                        && !id.is_empty() && id.len() <= 128
                    {
                        self.notices.retain(|n| n.id != id);
                        if self.closed_notices.len() >= 256 { self.closed_notices.pop_front(); }
                        self.closed_notices.push_back(id.to_owned());
                    }
                    if !self.awaiting_login && let Some(json) = s.strip_prefix("notice:")
                        && self.decisions[0] == Some(true)
                        && let Ok(mut n) = serde_json::from_str::<Notice>(json)
                    {
                        n.owner = std::rc::Rc::downgrade(&v);
                        self.received += 1;
                        self.enqueue(n);
                    }
                }
            }
            ctx.request_repaint();
        }
    }
    pub fn place(
        &mut self,
        parent: Raw,
        top: i32,
        show: bool,
        detached: bool,
        geometry: &mut Option<[i32; 4]>,
        max: &mut bool,
    ) {
        if let Some(v) = &self.run
            && !parent.is_null()
        {
            let title = CString::new(self.title.as_str()).unwrap_or_default();
            let mut r = geometry.unwrap_or_default();
            unsafe {
                mf_web_show(
                    v.0,
                    parent,
                    top,
                    show,
                    detached,
                    self.zoom,
                    title.as_ptr(),
                    r.as_mut_ptr(),
                    max,
                )
            }
            if detached && platform::valid(r) {
                *geometry = Some(r)
            }
            self.shown = show;
        }
    }
}
pub const HOME: &str = "https://corp.express/";
#[cfg(not(any(test, feature = "lab")))]
pub const LAB: &str = HOME;
#[cfg(any(test, feature = "lab"))]
pub const LAB: &str = "http://127.0.0.1:18073/";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn macos_queued_permissions_and_page_reload() {
        let mut web = Express::default();
        for index in [0, 1, 0, 2, 1, 8] {
            web.queue_permission(index);
        }
        assert_eq!(web.permission(), Some(0));
        assert_eq!(web.pending_permissions, [0, 1, 2]);
        web.notices.push_back(Notice::default());
        let revision = web.revision;
        web.new_document();
        assert_ne!(web.revision, revision);
        assert!(web.notices.is_empty() && web.permission().is_none());
        for choice in [false, true] {
            web.decisions[0] = Some(choice);
            web.queue_permission(0);
            assert!(web.permission().is_none());
        }
    }
    #[test]
    fn macos_logout_redirect_ignores_late_counts() {
        for url in [
            "https://local.invalid/logout",
            "https://local.invalid/login",
            "https://local.invalid/sign-in",
            "https://local.invalid/auth/login",
            "https://local.invalid/#/login",
            "https://local.invalid/#/logout?reason=expired",
            "https://local.invalid/session-expired",
        ] {
            let mut web = Express::default();
            web.logged_in();
            web.count(7);
            web.page_loaded("https://local.invalid/chats?next=/logout");
            assert!(web.signed);
            web.page_loaded(url);
            web.count(8);
            assert_eq!(web.phase, Phase::Expired);
            assert!(!web.signed && web.unread.is_none());
            web.logged_in();
            web.count(2);
            assert_eq!(web.unread, Some(2));
        }
    }
    #[test]
    fn late_web_activity_cannot_revive_logged_out_session() {
        let mut web = Express::default();
        web.allow_notifications = true;
        web.decisions[0] = Some(true);
        web.require_login(false);
        assert_eq!(web.phase, Phase::Login);
        for explicit in [false, true] {
            web.logged_in();
            web.count(4);
            assert_eq!(web.unread, Some(4));
            for i in 0..15 {
                web.enqueue(Notice { tag: i.to_string(), ..Default::default() });
            }
            web.enqueue(Notice { tag: "14".into(), ..Default::default() });
            assert_eq!(web.notices.len(), 12);
            assert_eq!(web.notices.iter().filter(|n| n.tag == "14").count(), 1);
            let revision = web.revision;
            web.queue_permission(1);
            web.require_login(explicit);
            assert!(web.permission().is_none());
            web.count(8);
            web.enqueue(Notice::default());
            assert_eq!(web.phase, Phase::Expired);
            assert!(web.revision > revision && web.unread.is_none());
            assert!(!web.activity && web.notices.is_empty());
        }
        web.logged_in();
        web.count(2);
        web.count(0);
        assert!(!web.activity && web.unread == Some(0));
    }
}
