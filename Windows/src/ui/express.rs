//! Optional eXpress tab. Only the native shell owns this object. No Mattermost
//! API, credential or HTTP client is passed to the web integration.
mod events;
pub(super) mod platform;
use eframe::egui::Context;
pub(super) use events::Notice;
#[cfg(feature = "lab")]
#[allow(unused_imports)]
pub use platform::test_mm;
#[cfg(feature = "lab")]
#[allow(dead_code)]
pub fn lab_received() -> usize {
    events::RECEIVED.load(std::sync::atomic::Ordering::Relaxed)
}
#[cfg(feature = "lab")]
#[allow(dead_code)]
pub fn lab_closed() -> usize {
    events::REPORTED_CLOSED.load(std::sync::atomic::Ordering::Relaxed)
}
use events::{Deferred, Rules};
use platform::{Float, wide};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::Foundation::{HWND, RECT},
    core::{Interface, PCWSTR, Result as WinResult},
};
use windows_sys::Win32::Foundation::HWND as Raw;

pub const HOME: &str = "https://corp.express/";
#[cfg(not(any(test, feature = "lab")))]
pub const LAB: &str = HOME;
#[cfg(any(test, feature = "lab"))]
pub const LAB: &str = "http://127.0.0.1:18073/";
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
fn is_login_path(uri: &str) -> bool {
    let Ok(url) = url::Url::parse(uri) else {
        return false;
    };
    [url.path(), url.fragment().unwrap_or("")]
        .into_iter()
        .any(|path| {
            matches!(
                path.split('?').next().unwrap_or("").trim_matches('/'),
                "login" | "sign-in" | "signin" | "auth/login" | "logout" | "session-expired"
            )
        })
}
fn signal(s: &str) -> Option<Event> {
    if let Some(v) = s.strip_prefix("mf:size:").filter(|v| v.len() <= 25) {
        let mut p = v.split(',');
        let arr = [
            p.next()?.parse().ok()?,
            p.next()?.parse().ok()?,
            p.next()?.parse().ok()?,
        ];
        return (p.next().is_none() && arr.iter().all(|n| *n <= 65536))
            .then_some(Event::Dimensions(arr));
    }
    match s {
        "mf:hidden" => Some(Event::Visibility(false)),
        "mf:visible" => Some(Event::Visibility(true)),
        "mf:login" => Some(Event::Signed(true)),
        "mf:logout" => Some(Event::Signed(false)),
        "mf:login-required" => Some(Event::LoginRequired),
        _ => s
            .strip_prefix("mf:unread:")
            .filter(|n| n.len() <= 8 && n.bytes().all(|c| c.is_ascii_digit()))
            .and_then(|n| n.parse().ok())
            .map(Event::Unread),
    }
}
// Only the lifecycle signals published in ExpressApp/express-widget. No DOM,
// storage, message body, cookie or network inspection. Nothing is sent back.
fn listener(origin: &str) -> String {
    let js = r#"(()=>{
        if (window!==window.top || location.origin!==ORIGIN) return;
        let ticket;
        const visibility=()=>chrome.webview.postMessage(document.hidden?'mf:hidden':'mf:visible');
        document.addEventListener('visibilitychange',visibility);visibility();
const reportSize=()=>{clearTimeout(ticket);ticket=setTimeout(()=>chrome.webview.postMessage("mf:size:"+[innerWidth,innerHeight,Math.round(devicePixelRatio*100)].join(",")),120)};
window.addEventListener("resize", reportSize);reportSize();
window.addEventListener('message', e=>{
            if(e.source!==window || e.origin!==location.origin || !e.data) return;
            const {type,payload}=e.data;
            if(type==='login'||(type==='appLoaded'&&payload===true)) chrome.webview.postMessage('mf:login');
            if(type==='logout') chrome.webview.postMessage('mf:logout');
            if(type==='appLoaded'&&payload===false) chrome.webview.postMessage('mf:login-required');
            if(type==='unreadChatsCounter'&&Number.isSafeInteger(payload?.counter)&&payload.counter>=0)
                chrome.webview.postMessage('mf:unread:'+payload.counter);
        });
    })();"#;
    js.replace("ORIGIN", &serde_json::to_string(origin).unwrap_or_default())
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccessProblem {
    #[default]
    Chain,
    Host,
    Expired,
    Revoked,
    Client,
    Proxy,
    SignIn,
    Denied,
    Sso,
    Popup,
    Profile,
}
impl AccessProblem {
    fn from_navigation(status: COREWEBVIEW2_WEB_ERROR_STATUS, http: i32) -> Option<Self> {
        Some(match status {
            COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED => return None,
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT => Self::Host,
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED => Self::Expired,
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => Self::Revoked,
            COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS => Self::Client,
            COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => Self::Chain,
            COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED => Self::Proxy,
            _ if http == 407 => Self::Proxy,
            _ if http == 403 => Self::Denied,
            _ if http == 401
                || status
                    == COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED =>
            {
                Self::SignIn
            }
            _ => return None,
        })
    }
    pub fn hint(self, en: bool) -> &'static str {
        let (ru, eng) = match self {
            Self::Chain => (
                "WebView2 не смог проверить сертификат. Проверьте цепочку доверия Windows с администратором и повторите подключение.",
                "WebView2 could not verify the certificate. Check Windows trust with your administrator and reconnect.",
            ),
            Self::Host => (
                "Сертификат выдан для другого адреса. Проверьте адрес eXpress или SSO и VPN.",
                "Certificate name mismatch. Check the eXpress or SSO URL and VPN.",
            ),
            Self::Expired => (
                "Проверьте дату и время Windows и срок действия сертификата.",
                "Check the Windows clock and certificate validity period.",
            ),
            Self::Revoked => (
                "Сертификат отозван. Обратитесь к администратору.",
                "Certificate revoked. Contact your administrator.",
            ),
            Self::Client => (
                "Сервер отклонил клиентский сертификат. Уточните требования к входу.",
                "Client certificate rejected. Check sign-in requirements.",
            ),
            Self::Proxy => (
                "Прокси требует входа. Проверьте настройки прокси Windows.",
                "Proxy sign-in required. Check Windows proxy settings.",
            ),
            Self::SignIn => (
                "Сервер запросил авторизацию. Проверьте способ входа в eXpress или SSO.",
                "Authentication required. Check your eXpress or SSO sign-in method.",
            ),
            Self::Denied => (
                "Сервер запретил доступ. Проверьте VPN и права учётной записи.",
                "Access denied. Check VPN and account permissions.",
            ),
            Self::Profile => (
                "WebView2 выбрал другой каталог профиля. Проверьте политику папок браузера с администратором. Данные аккаунтов не объединены.",
                "WebView2 redirected the profile folder. Check browser policy with your administrator. Accounts have not been merged.",
            ),
            Self::Popup => (
                "Окно входа не открылось или завершило работу. Закройте лишние окна входа и повторите попытку.",
                "The sign-in window could not open or stopped responding. Close unused sign-in windows and try again.",
            ),
            Self::Sso => (
                "Переход заблокирован. Сверьте адрес сайта входа с администратором и проверьте список доверенных сайтов SSO.",
                "Navigation blocked. Confirm the login site with your administrator and check trusted SSO sites.",
            ),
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
    Offline,
    Access(AccessProblem),
    Expired,
    Unavailable,
    Failed,
    Blocked,
    Clearing,
    Cleared,
}
fn login_required(signed: bool, current: Phase) -> Phase {
    if signed || current == Phase::Expired {
        Phase::Expired
    } else {
        Phase::Login
    }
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
            Self::Access(AccessProblem::Proxy) => {
                ("Требуется вход на прокси", "Proxy sign-in required")
            }
            Self::Access(AccessProblem::SignIn | AccessProblem::Denied | AccessProblem::Sso) => {
                ("Проверьте доступ", "Check access")
            }
            Self::Access(AccessProblem::Profile) => {
                ("Конфликт профилей WebView2", "WebView2 profile conflict")
            }
            Self::Access(AccessProblem::Popup) => ("Не удалось открыть окно", "Window unavailable"),
            Self::Access(_) => ("Ошибка сертификата", "Certificate error"),
            Self::Offline => ("Нет соединения", "Connection lost"),
            Self::Expired => (
                "Сессия истекла · войдите снова",
                "Session expired · sign in again",
            ),
            Self::Unavailable => ("WebView2 недоступен", "WebView2 unavailable"),
            Self::Failed => ("Ошибка WebView2", "WebView2 error"),
            Self::Blocked => ("Переход заблокирован", "Navigation blocked"),
            Self::Clearing => ("Очистка данных…", "Clearing data…"),
            Self::Cleared => ("Локальные данные очищены", "Local data removed"),
        };
        if en { eng } else { ru }
    }
}
const PERMISSIONS: [COREWEBVIEW2_PERMISSION_KIND; 5] = [
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
    COREWEBVIEW2_PERMISSION_KIND_CAMERA,
    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
    COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
];
struct Request {
    args: ICoreWebView2PermissionRequestedEventArgs,
    _wait: Deferred,
    index: usize,
}
impl Request {
    fn complete(&self, choice: Option<bool>) -> bool {
        unsafe {
            if let Ok(opts) = self
                .args
                .cast::<ICoreWebView2PermissionRequestedEventArgs3>()
            {
                let _ = opts.SetSavesInProfile(choice.is_some());
            }
            self.args
                .SetState(if choice == Some(true) {
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                })
                .is_ok()
        }
    }
}
enum Event {
    Toggle,
    Dock,
    Zoom(i32),
    Dimensions([u32; 3]),
    Changed(usize, Option<bool>, bool),
    Environment(Option<ICoreWebView2Environment>),
    Controller(u32, Option<ICoreWebView2Controller>),
    Navigate,
    Loaded(bool, bool),
    Access(AccessProblem),
    Warning(AccessProblem),
    Signed(bool),
    LoginRequired,
    Route,
    Unread(u32),
    Blocked,
    Switch(usize),
    LoginRoute,
    Visibility(bool),
    Permissions([Option<bool>; 5]),
    Crash,
    Close(u32),
    Cleared(bool),
    Notice(Notice),
    External(String),
    Permission(Request),
    Download(events::Save, Deferred, String),
    Popup(ICoreWebView2NewWindowRequestedEventArgs, Deferred),
}
type Inbox = RefCell<VecDeque<Event>>;
#[derive(Clone)]
struct Dispatch {
    queue: Weak<Inbox>,
    ctx: Context,
}
impl Dispatch {
    fn wake(&self) {
        self.ctx.request_repaint();
    }
    fn send(&self, event: Event) {
        if let Some(q) = self.queue.upgrade()
            && q.borrow().len() < 128
        {
            q.borrow_mut().push_back(event);
            self.wake();
        } else if let Event::Controller(_, Some(c)) = event {
            unsafe {
                let _ = c.Close();
            }
        }
    }
}
struct View {
    ctl: ICoreWebView2Controller,
    web: ICoreWebView2,
    parent: Raw,
    bounds: RECT,
    visible: bool,
    location: Option<[i32; 4]>,
}
impl View {
    fn place(&mut self, parent: Raw, rect: RECT, visible: bool) -> WinResult<()> {
        if parent.is_null() {
            return Ok(());
        }
        unsafe {
            let moved = self.parent != parent;
            // Release keyboard focus while the original HWND still owns the child.
            if self.visible && (moved || !visible) {
                use windows::Win32::UI::{
                    Input::KeyboardAndMouse::{GetFocus, SetFocus},
                    WindowsAndMessaging::IsChild,
                };
                if IsChild(HWND(self.parent), GetFocus()).as_bool() {
                    let _ = SetFocus(Some(HWND(self.parent)));
                }
            }
            if moved {
                self.ctl.SetParentWindow(HWND(parent))?;
                self.parent = parent;
            }
            if self.bounds != rect || moved {
                self.ctl.SetBounds(rect)?;
                self.bounds = rect;
            }
            let geo = platform::position(parent);
            if self.location != geo || moved {
                self.location = geo;
                self.ctl.NotifyParentWindowPositionChanged()?;
            }
            if self.visible != visible || moved {
                self.ctl.SetIsVisible(visible)?;
                self.visible = visible;
            }
        }
        Ok(())
    }
    // On Windows restore the renderer can report a visible document while
    // IsVisible still reads false. Repeating false is a no-op on that runtime.
    // Reconcile the controller outside the client clip at unchanged viewport size.
    fn reconcile_hidden(&self) -> WinResult<()> {
        if self.visible || self.bounds.right <= self.bounds.left {
            return Ok(());
        }
        let mut clipped = self.bounds;
        clipped.left -= clipped.right;
        clipped.right = 0;
        unsafe {
            self.ctl.SetBounds(clipped)?;
            let res = self
                .ctl
                .SetIsVisible(true)
                .and_then(|_| self.ctl.SetIsVisible(false));
            if res.is_ok() {
                self.ctl.SetBounds(self.bounds)?
            }
            res
        }
    }
    fn focus(&self) {
        unsafe {
            let _ = self
                .ctl
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ctl.Close();
        }
    }
}
struct Popup {
    view: Option<View>,
    host: Float,
    pending: Option<(ICoreWebView2NewWindowRequestedEventArgs, Deferred)>,
}
struct Running {
    main: Option<View>,
    popup: HashMap<u32, Popup>,
    counter: u32,
    float: Option<Float>,
    env: Option<ICoreWebView2Environment>,
    rules: Rules,
    queue: Rc<Inbox>,
    dispatch: Dispatch,
    url: String,
    profile: PathBuf,
    launched: Instant,
    clearing: bool,
    focus: bool,
}
impl Running {
    fn create_controller(&self, id: u32, parent: Raw) -> WinResult<()> {
        let Some(env) = self.env.as_ref() else {
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ));
        };
        let tx = self.dispatch.clone();
        let cb = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, control| {
                tx.send(Event::Controller(
                    id,
                    if result.is_ok() { control } else { None },
                ));
                Ok(())
            },
        ));
        unsafe { env.CreateCoreWebView2Controller(HWND(parent), &cb) }
    }
    fn init(&mut self, env: ICoreWebView2Environment, parent: Raw) -> WinResult<()> {
        let tx = self.dispatch.clone();
        unsafe {
            let mut path = windows::core::PWSTR::null();
            env.cast::<ICoreWebView2Environment7>()?
                .UserDataFolder(&mut path)?;
            let actual = PathBuf::from(take_pwstr(path));
            if !same_folder(&actual, &self.profile) {
                return Err(windows::core::Error::from_hresult(
                    windows::Win32::Foundation::E_ACCESSDENIED,
                ));
            }
            env.cast::<ICoreWebView2Environment5>()?
                .add_BrowserProcessExited(
                    &BrowserProcessExitedEventHandler::create(Box::new(move |_, _| {
                        tx.send(Event::Crash);
                        Ok(())
                    })),
                    &mut 0,
                )?;
        }
        self.env = Some(env);
        self.create_controller(0, parent)
    }
    fn ready(&mut self, id: u32, c: ICoreWebView2Controller, parent: Raw) -> WinResult<bool> {
        let tx = self.dispatch.clone();
        unsafe {
            c.SetIsVisible(false)?;
            let (web, notifications) = match events::configure(&c, &tx, id, self.rules.clone()) {
                Ok(v) => v,
                Err(e) => {
                    let _ = c.Close();
                    return Err(e);
                }
            };
            let mut view = View {
                ctl: c,
                web,
                parent,
                bounds: Default::default(),
                visible: false,
                location: None,
            };
            if id != 0 {
                if let Some(p) = self.popup.get_mut(&id)
                    && let Some((args, _wait)) = p.pending.take()
                {
                    view.parent = p.host.0;
                    args.SetNewWindow(&view.web)?;
                    // Only show a ready popup when its owning account is visible.
                    p.view = Some(view);
                }
                return Ok(false);
            }
            if self.clearing {
                let profile = view
                    .web
                    .cast::<ICoreWebView2_13>()?
                    .Profile()?
                    .cast::<ICoreWebView2Profile2>()?;
                profile.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(
                    Box::new(move |v| {
                        tx.send(Event::Cleared(v.is_ok()));
                        Ok(())
                    }),
                ))?;
            } else {
                let code = wide(&listener(&self.rules.origin));
                view.web.AddScriptToExecuteOnDocumentCreated(
                    PCWSTR(code.as_ptr()),
                    &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                        move |_, _| {
                            tx.send(Event::Navigate);
                            Ok(())
                        },
                    )),
                )?;
            }
            self.main = Some(view);
            Ok(notifications)
        }
    }
}
fn read_permissions(view: &View, origin: &str, tx: Dispatch) -> WinResult<()> {
    let origin = origin.to_owned();
    unsafe {
        view.web
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile4>()?
            .GetNonDefaultPermissionSettings(
                &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
                    move |result, items| {
                        if result.is_ok()
                            && let Some(items) = items
                        {
                            let mut decisions = [None; 5];
                            let mut count = 0;
                            items.Count(&mut count)?;
                            for i in 0..count {
                                let v = items.GetValueAtIndex(i)?;
                                if events::read(|p| v.PermissionOrigin(p)).trim_end_matches('/')
                                    != origin
                                {
                                    continue;
                                }
                                let mut kind = Default::default();
                                v.PermissionKind(&mut kind)?;
                                let mut state = Default::default();
                                v.PermissionState(&mut state)?;
                                if let Some(i) = PERMISSIONS.iter().position(|k| *k == kind) {
                                    decisions[i] = match state {
                                        COREWEBVIEW2_PERMISSION_STATE_ALLOW => Some(true),
                                        COREWEBVIEW2_PERMISSION_STATE_DENY => Some(false),
                                        _ => None,
                                    };
                                }
                            }
                            tx.send(Event::Permissions(decisions));
                        } else {
                            tx.send(Event::Changed(0, None, false));
                        }
                        Ok(())
                    },
                )),
            )
    }
}
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(),b.canonicalize()),(Ok(x),Ok(y)) if x==y)
}
fn profile(root: &Path, url: &str) -> PathBuf {
    root.join("eXpress")
        .join(format!("{:x}", Sha256::digest(url.as_bytes())))
}
// Older versions separated URL hashes into a long per-instance hierarchy.
// Never move WebView data or treat a failed existence check as an empty
// account. A fresh profile gets a short, deterministic, per-instance path
// so Chromium still has room for nested cache and service worker files.
fn profile_for(root: &Path, instance: u64, url: &str) -> PathBuf {
    let legacy = if instance == 0 {
        profile(root, url)
    } else {
        profile(&root.join("Instances").join(format!("{instance:016x}")), url)
    };
    if legacy.try_exists().unwrap_or(true) {
        return legacy;
    }
    let digest = Sha256::new()
        .chain_update(instance.to_le_bytes())
        .chain_update(url.as_bytes())
        .finalize();
    let key = format!("{digest:x}");
    // Reuse the directory covered by explicit profile removal in the installer.
    root.join("eXpress").join(&key[..32])
}

#[derive(Default)]
pub struct Express {
    run: Option<Running>,

    pub phase: Phase,
    pub warning: Option<AccessProblem>,
    pub signed: bool,
    pub home: bool,
    pub unread: Option<u32>,
    pub activity: bool,
    pub hosted_notifications: bool,
    pub requested: Option<usize>,
    pub site_visible: Option<bool>,
    pub loaded: bool,
    pub login_route: bool,
    awaiting_login: bool,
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
    pub revision: u64,
    pub shown: bool,
    pub lab: bool,
    pub root: PathBuf,
    pub next_retry: Option<Instant>,
    pub resume_visible: bool,
    hidden_login: Option<Instant>,
    failures: VecDeque<Instant>,
    pub zoom: i32,
    applied: i32,
    viewport: [u32; 3],
    pub toggle: bool,
    pub drop_test: bool,
    pending: VecDeque<Request>,
    pub permission_error: bool,
    pub decisions: [Option<bool>; 5],
    permission_updated: [bool; 5],
    pub allow_notifications: bool,

    apartment: Option<platform::Apartment>,
}
impl Express {
    pub fn new(lab: bool) -> Self {
        let lab = cfg!(any(test, feature = "lab")) && lab;
        let root = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(if cfg!(any(test, feature = "lab")) && lab {
                r"MatterFlowLab\test-web"
            } else {
                "MatterFlow"
            });
        Self {
            lab,
            zoom: 100,
            root,
            ..Default::default()
        }
    }
    #[cfg(any(feature = "lab", test))]
    #[allow(dead_code)] // Isolated loopback test surface.
    pub fn lab_view(&self) -> Option<ICoreWebView2> {
        let r = self.run.as_ref()?;
        (self.lab && r.url == LAB)
            .then(|| r.main.as_ref().map(|v| v.web.clone()))
            .flatten()
    }
    pub(super) fn has_profile(&self, url:&str)->bool {
        // Only used to determine whether the original empty placeholder may
        // be assigned on first use. Unreadable profile directories count as used.
        self.instance!=0 || !self.root.is_absolute() || profile_for(&self.root,self.instance,url).try_exists().unwrap_or(true)
    }
    pub fn windows(&self) -> usize {
        self.run
            .as_ref()
            .map_or(0, |r| r.popup.len() + usize::from(r.main.is_some()))
    }
    pub fn active(&self) -> bool {
        self.run.is_some()
    }
    pub fn focus(&mut self) {
        if let Some(r) = &mut self.run {
            if let Some(f) = &r.float {
                platform::activate(f.0);
            }
            r.focus = true;
        }
    }
    pub fn host(&self) -> Option<Raw> {
        self.run.as_ref()?.float.as_ref().map(|w| w.0)
    }
    pub fn permission(&self) -> Option<usize> {
        self.pending.front().map(|v| v.index)
    }
    pub fn answer(&mut self, choice: Option<bool>) {
        if let Some(req) = self.pending.pop_front() {
            let i = req.index;
            if req.complete(choice) {
                self.permission_updated[i] = true;
                self.decisions[i] = choice;
            } else {
                self.permission_error = true
            }
        }
    }
    pub fn change_permission(&mut self, index: usize, choice: Option<bool>) {
        let Some(r) = &self.run else { return };
        let Some(v) = &r.main else { return };
        let Some(&kind) = PERMISSIONS.get(index) else {
            return;
        };
        let tx = r.dispatch.clone();
        let state = match choice {
            None => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
            Some(true) => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            _ => COREWEBVIEW2_PERMISSION_STATE_DENY,
        };
        let result = (|| unsafe {
            v.web
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast::<ICoreWebView2Profile4>()?
                .SetPermissionState(
                    kind,
                    PCWSTR(wide(&r.rules.origin).as_ptr()),
                    state,
                    &SetPermissionStateCompletedHandler::create(Box::new(move |result| {
                        tx.send(Event::Changed(index, choice, result.is_ok()));
                        Ok(())
                    })),
                )
        })();
        self.permission_error = result.is_err()
    }
    pub fn stats(&self) -> String {
        let Some(v) = self.run.as_ref().and_then(|r| r.main.as_ref()) else {
            return String::from("eXpress · —");
        };
        let c = platform::client(v.parent);
        let mut b = RECT::default();
        let mut z = 1.;
        let dpi = unsafe {
            let _ = v.ctl.Bounds(&mut b);
            let _ = v.ctl.ZoomFactor(&mut z);
            windows::Win32::UI::HiDpi::GetDpiForWindow(HWND(v.parent))
        };
        let [x, y, dpr] = self.viewport;
        format!(
            "HWND {}×{} · WebView {}×{} +{} · CSS {}×{} · DPR {:.2} · DPI {} · {:.0}% · Notifications {}",
            c.right,
            c.bottom,
            b.right - b.left,
            b.bottom - b.top,
            b.top,
            x,
            y,
            dpr as f64 / 100.,
            dpi,
            z * 100.,
            self.hosted_notifications
        )
    }
    pub fn stop(&mut self, phase: Phase) {
        while self.permission().is_some() {
            self.answer(None)
        }
        self.decisions = Default::default();
        self.permission_updated = Default::default();
        self.permission_error = false;
        self.viewport = [0; 3];
        self.loaded = false;
        self.site_visible = None;
        self.login_route = false;
        self.awaiting_login = false;
        self.permission_checked = false;
        self.requested = None;
        self.toggle = false;
        self.drop_test = false;
        self.applied = 0;
        if let Some(mut r) = self.run.take() {
            r.popup.clear();
            r.main.take();
            r.float.take();
            self.revision += 1;
        }
        self.phase = phase;
        self.warning = if let Phase::Access(cause) = phase {
            Some(cause)
        } else {
            None
        };
        self.home = false;
        self.notices.clear();
        self.signed = false;

        self.unread = None;
        self.activity = false;
        self.hosted_notifications = false;
        self.shown = false;
        self.next_retry = None;
        self.hidden_login = None;
        self.resume_visible = false;
        self.detach_closed = false;
    }
    // Preserve an in-progress login on a short switch, only with background
    // consent. A single deadline avoids polling when minimized.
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
        let profile = profile_for(&self.root, self.instance, url.as_str());
        if clear && matches!(profile.try_exists(), Ok(false)) {
            self.phase = Phase::Cleared;
            return;
        }
        if self.apartment.is_none() {
            self.apartment = platform::Apartment::init().ok()
        }
        if self.apartment.is_none() {
            return;
        }
        let queue = Rc::new(RefCell::new(VecDeque::new()));
        let tx = Dispatch {
            queue: Rc::downgrade(&queue),
            ctx: ctx.clone(),
        };
        let send = tx.clone();
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, e| {
                send.send(Event::Environment(if result.is_ok() { e } else { None }));
                Ok(())
            }));
        if !platform::start(&self.root, &profile, &handler) {
            return;
        }
        self.phase = if clear {
            Phase::Clearing
        } else {
            Phase::Starting
        };
        self.run = Some(Running {
            main: None,
            popup: Default::default(),
            counter: 0,
            float: None,
            env: None,
            rules: Rules {
                origin: url.origin().ascii_serialization(),
                trusted,
                lab: self.lab,
                shortcuts: Rc::new(Cell::new(0)),
            },
            url: url.into(),
            queue,
            dispatch: tx,
            profile,
            launched: Instant::now(),
            clearing: clear,
            focus: !restore,
        });
        if restore {
            self.phase = Phase::Restoring;
        }
        ctx.request_repaint_after(Duration::from_secs(25));
    }

    pub fn pump(&mut self, ctx: &Context, parent: Raw, shortcuts: usize) {
        if parent.is_null() {
            return;
        }
        if let Some(r) = &self.run {
            r.rules.shortcuts.set(shortcuts)
        }
        for _ in 0..64 {
            let Some(r) = &mut self.run else { return };
            let ev = r.queue.borrow_mut().pop_front();
            let Some(ev) = ev else { break };
            // A navigation or retry can change Phase before an explicit sign-in.
            // Ignore late activity from the signed-out page until login is confirmed.
            if self.awaiting_login && matches!(&ev, Event::Unread(_) | Event::Notice(_)) {
                continue;
            }
            let owner = r.float.as_ref().map_or(parent, |f| f.0);
            match ev {
                Event::Environment(Some(env)) => {
                    if let Err(e) = r.init(env, parent) {
                        self.stop(if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
                            Phase::Access(AccessProblem::Profile)
                        } else {
                            Phase::Unavailable
                        })
                    }
                }
                Event::Environment(None) => self.stop(Phase::Unavailable),
                Event::Controller(id, c) => {
                    let result = c.and_then(|c| r.ready(id, c, parent).ok());
                    if id == 0 {
                        if let Some(supported) = result {
                            self.hosted_notifications = supported;
                            if let Some(view) = &r.main {
                                self.permission_error =
                                    read_permissions(view, &r.rules.origin, r.dispatch.clone())
                                        .is_err()
                            }
                        } else {
                            self.stop(Phase::Failed)
                        }
                    } else if result.is_none() {
                        self.warning = Some(AccessProblem::Popup);
                        r.popup.remove(&id);
                    }
                }
                Event::Navigate => {
                    if let Some(v) = &r.main
                        && unsafe { v.web.Navigate(PCWSTR(wide(&r.url).as_ptr())) }.is_err()
                    {
                        self.stop(Phase::Failed)
                    }
                }
                Event::Warning(cause) => self.warning = Some(cause),
                Event::Access(cause) => {
                    // Drop the failed view only. Retry reuses the same cookie/profile directory.
                    let floating=r.float.is_some();
                    self.stop(Phase::Access(cause));
                    self.detach_closed=floating;
                }
                Event::Loaded(ok, home) => {
                    self.home = home;
                    self.loaded = ok && home;
                    self.phase = if !ok {
                        Phase::Offline
                    } else if self.login_route && self.phase != Phase::Expired {
                        Phase::Login
                    } else if self.signed && home {
                        Phase::Ready
                    } else if self.phase == Phase::Expired {
                        Phase::Expired
                    } else if home {
                        Phase::Unknown
                    } else {
                        Phase::Login
                    };
                }
                Event::Permissions(d) => {
                    for (i, state) in d.into_iter().enumerate() {
                        if !self.permission_updated[i] { self.decisions[i] = state; }
                    }
                    self.permission_checked = true;
                }
                Event::Visibility(visible) => {
                    if visible
                        && !self.shown
                        && self.site_visible == Some(false)
                        && let Some(view) = &r.main
                        && view.reconcile_hidden().is_err()
                    {
                        r.dispatch.send(Event::Crash)
                    }
                    self.site_visible = Some(visible)
                }
                Event::LoginRoute => {
                    self.login_route = true;
                    if self.phase != Phase::Expired {
                        self.phase = Phase::Login
                    }
                }
                Event::Route => {
                    self.login_route = false;
                    if matches!(self.phase, Phase::Login | Phase::Expired) {
                        self.phase = if self.signed {
                            Phase::Ready
                        } else {
                            Phase::Unknown
                        };
                    }
                }
                Event::LoginRequired => {
                    // An unauthenticated initial page is not evidence that a session expired.
                    self.phase = login_required(self.signed, self.phase);
                    self.awaiting_login |= self.phase == Phase::Expired;
                    self.signed = false;
                    self.login_route = true;
                    self.unread = None;
                    self.activity = false;
                    self.notices.clear();
                    self.revision += 1;
                }
                Event::Signed(signed) => {
                    self.signed = signed;
                    self.awaiting_login = !signed;
                    if signed {
                        self.warning = None;
                    }
                    self.login_route = false;

                    if signed {
                        self.phase = Phase::Ready
                    } else {
                        self.phase = Phase::Expired;
                        self.unread = None;
                        self.activity = false;
                        self.notices.clear();
                        self.revision += 1;
                    }
                }
                Event::Unread(n) => {
                    self.unread = Some(n);
                    // An explicit zero supersedes a notice received in the background.
                    if n == 0 {
                        self.activity = false;
                    }
                }
                Event::Notice(note) => {
                    self.last_notice = Some((jiff::Timestamp::now().as_millisecond(), 0));
                    self.received += 1;
                    if self.allow_notifications && self.phase != Phase::Expired {
                        if !self.shown {
                            self.activity = true;
                        }
                        if !note.tag.is_empty() {
                            self.notices.retain(|v| v.tag != note.tag);
                        }
                        if self.notices.len() >= 12 {
                            self.notices.pop_front();
                        }
                        self.notices.push_back(note)
                    }
                }
                Event::Permission(req) => {
                    if self.pending.len() < 8 {
                        self.pending.push_back(req)
                    }
                }
                Event::Changed(i, c, ok) => {
                    self.permission_error = !ok;
                    if ok {
                        self.permission_updated[i] = true;
                        self.decisions[i] = c;
                    }
                }
                Event::Zoom(delta) => {
                    self.zoom = if delta == 0 {
                        100
                    } else {
                        (self.zoom + delta).clamp(50, 200)
                    }
                }
                Event::Dimensions(size) => self.viewport = size,
                Event::Toggle => self.toggle = true,
                Event::Dock => self.drop_test = true,
                Event::Download(mut request, wait, name) => {
                    let a = &request.0;
                    if cfg!(any(test, feature = "lab")) && self.lab {
                        println!("download requested");
                        unsafe {
                            if let Ok(op) = a.DownloadOperation() {
                                let _ = op.add_StateChanged(
                                    &StateChangedEventHandler::create(Box::new(|sender, _| {
                                        if let Some(op) = sender {
                                            let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                                            let mut reason =
                                                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                                            op.State(&mut state)?;
                                            op.InterruptReason(&mut reason)?;
                                            println!(
                                                "download state {} reason {}",
                                                state.0, reason.0
                                            );
                                        }
                                        Ok(())
                                    })),
                                    &mut 0,
                                );
                            }
                        }
                    }
                    let path = if cfg!(any(test, feature = "lab")) && self.lab {
                        Some(self.root.join("fixture-download.bin"))
                    } else {
                        rfd::FileDialog::new()
                            .set_title("eXpress · Сохранить файл")
                            .set_file_name(name)
                            .save_file()
                    };
                    let accepted = path
                        .as_deref()
                        .filter(|p| p.is_absolute() && !p.exists())
                        .and_then(|p| p.to_str())
                        .filter(|p| !p.starts_with(r"\\"));
                    unsafe {
                        if let Some(file) = accepted
                            && a.SetResultFilePath(PCWSTR(wide(&file.replace('/', "\\")).as_ptr()))
                                .is_ok()
                        {
                            request.1 = true;
                            if cfg!(any(test, feature = "lab")) && self.lab {
                                println!("test destination accepted");
                            }
                        }
                    }
                    drop(request);
                    drop(wait);
                }
                Event::External(url) => {
                    if !self.lab
                        && let Some(u) = parse_url(&url, false, false)
                        && platform::question(
                            owner,
                            &format!(
                                "Открыть ссылку на {} в системном браузере?",
                                u.origin().ascii_serialization()
                            ),
                        )
                    {
                        ctx.open_url(eframe::egui::OpenUrl::new_tab(url))
                    }
                }
                Event::Popup(a, wait) => {
                    if r.popup.len() >= 4 {
                        self.warning = Some(AccessProblem::Popup);
                        continue;
                    }
                    r.counter = r.counter.wrapping_add(1).max(1);
                    let id = r.counter;
                    if let Some(host) =
                        Float::create(r.dispatch.clone(), id, "eXpress · MatterFlow", None)
                        && r.create_controller(id, host.0).is_ok()
                    {
                        r.popup.insert(
                            id,
                            Popup {
                                view: None,
                                host,
                                pending: Some((a, wait)),
                            },
                        );
                    } else {
                        self.warning = Some(AccessProblem::Popup);
                    }
                }
                Event::Blocked => {
                    self.warning = Some(AccessProblem::Sso);
                    self.phase = Phase::Blocked
                }
                Event::Switch(web) => self.requested = Some(web),
                Event::Close(0) => self.detach_closed = true,
                Event::Close(id) => {
                    r.popup.remove(&id);
                }
                Event::Cleared(ok) => self.stop(if ok { Phase::Cleared } else { Phase::Failed }),
                Event::Crash => {
                    let clear = r.clearing;
                    self.stop(Phase::Failed);
                    self.failures
                        .retain(|d| d.elapsed() < Duration::from_secs(60));
                    if self.failures.len() < 2 && !clear {
                        self.failures.push_back(Instant::now());
                        self.next_retry = Some(Instant::now() + Duration::from_secs(2));
                        ctx.request_repaint_after(Duration::from_secs(2));
                    }
                }
            }
        }
        if let Some(r) = &self.run {
            if !r.queue.borrow().is_empty() {
                ctx.request_repaint()
            }
            if matches!(
                self.phase,
                Phase::Starting | Phase::Restoring | Phase::Clearing
            ) && r.launched.elapsed() > Duration::from_secs(24)
            {
                self.stop(Phase::Failed);
            }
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
        let Some(r) = &mut self.run else { return };
        if r.clearing {
            return;
        }
        let Some(v) = &mut r.main else { return };
        if detached && r.float.is_none() {
            if let Some(win) = Float::create(
                r.dispatch.clone(),
                0,
                &format!("{}  ·  MatterFlow", self.title),
                *geometry,
            ) {
                win.show(*max);
                r.float = Some(win);
                r.focus = true;
            } else {
                self.detach_closed = true;
                return;
            }
        }
        if let Some(win) = &r.float {
            if let Some(pos) = platform::geometry(win.0) {
                *geometry = Some(pos)
            }
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                if IsIconic(win.0) == 0 {
                    *max = IsZoomed(win.0) != 0
                }
            }
        }
        let target = if detached {
            r.float.as_ref().map_or(parent, |h| h.0)
        } else {
            parent
        };
        let mut b = platform::client(target);
        if !detached {
            b.top = top.clamp(0, b.bottom.max(0))
        }
        self.shown = show
            && b.right > 0
            && b.bottom > b.top
            && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsIconic(target) == 0 };
        if self.applied != self.zoom
            && unsafe { v.ctl.SetZoomFactor(f64::from(self.zoom) / 100.) }.is_ok()
        {
            self.applied = self.zoom;
        }
        if v.place(target, b, self.shown).is_err() {
            r.dispatch.send(Event::Crash);
            return;
        }
        if !detached {
            r.float.take();
        }
        if self.shown {
            if unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == target
            } {
                self.activity = false;
            }
            if r.focus {
                v.focus();
                r.focus = false;
            }
        }
        for p in r.popup.values_mut() {
            if let Some(view) = &mut p.view {
                let changed = view.visible != self.shown;
                if view
                    .place(p.host.0, platform::client(p.host.0), self.shown)
                    .is_err()
                {
                    self.warning = Some(AccessProblem::Popup);
                } else if changed {
                    if self.shown {
                        p.host.show(false)
                    } else {
                        p.host.hide()
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initial_auth_challenge_is_not_logout() {
        assert!(matches!(
            signal("mf:login-required"),
            Some(Event::LoginRequired)
        ));
        assert!(matches!(signal("mf:logout"), Some(Event::Signed(false))));
        assert_eq!(login_required(false, Phase::Starting), Phase::Login);
        assert_eq!(login_required(false, Phase::Login), Phase::Login);
        assert_eq!(login_required(true, Phase::Ready), Phase::Expired);
        assert_eq!(login_required(false, Phase::Expired), Phase::Expired);
    }
    #[test]
    fn expired_web_page_cannot_restore_activity_before_login() {
        let ctx = Context::default();
        for end in ["mf:logout", "mf:login-required"] {
            let mut web = Express::new(true);
            let queue = Rc::new(Inbox::default());
            let tx = Dispatch { queue: Rc::downgrade(&queue), ctx: ctx.clone() };
            web.run = Some(Running {
                main: None, popup: Default::default(), counter: 0, float: None, env: None,
                rules: Rules {
                    origin: "http://127.0.0.1".into(), trusted: vec![], lab: true,
                    shortcuts: Rc::new(Cell::new(0)),
                },
                url: "http://127.0.0.1/".into(), queue, dispatch: tx.clone(),
                profile: Default::default(), launched: Instant::now(), clearing: false, focus: false,
            });
            let send = |web: &mut Express, event| {
                tx.send(event);
                // No WebView or native calls for these in-memory lifecycle events.
                web.pump(&ctx, std::ptr::dangling_mut(), 0);
            };
            send(&mut web, Event::Signed(true));
            send(&mut web, Event::Unread(2));
            assert_eq!(web.unread, Some(2));
            web.activity = true;
            send(&mut web, signal(end).unwrap());
            assert_eq!(web.phase, Phase::Expired);
            send(&mut web, Event::Unread(3));
            assert!(web.unread.is_none() && !web.activity);
            send(&mut web, Event::Route);
            send(&mut web, Event::Unread(4));
            assert!(web.unread.is_none());
            send(&mut web, Event::Signed(true));
            send(&mut web, Event::Unread(5));
            assert_eq!(web.unread, Some(5));
            web.activity = true;
            send(&mut web, Event::Unread(0));
            assert_eq!(web.unread, Some(0));
            assert!(!web.activity);
        }
    }

    #[test]
    fn distinguish_transport_from_access() {
        use AccessProblem::*;
        for (status, http, expected) in [
            (
                COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID,
                401,
                Some(Chain),
            ),
            (
                COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT,
                0,
                Some(Host),
            ),
            (
                COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED,
                0,
                Some(Expired),
            ),
            (
                COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED,
                0,
                Some(Revoked),
            ),
            (
                COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS,
                0,
                Some(Client),
            ),
            (COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, 401, Some(SignIn)),
            (COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, 403, Some(Denied)),
            (COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, 407, Some(Proxy)),
            (COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, 200, None),
            (COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, 401, None),
        ] {
            assert_eq!(AccessProblem::from_navigation(status, http), expected);
        }
    }
    #[test]
    fn short_profiles_do_not_mix_accounts_or_replace_old_sessions() {
        let root = std::env::temp_dir().join(format!("mf-profile-{:016x}", rand::random::<u64>()));
        let first = profile_for(&root, 0, HOME);
        let another = profile_for(&root, 17, HOME);
        assert_ne!(first, another);
        assert_ne!(another, profile_for(&root, 17, "https://example.invalid/"));
        assert!(another.starts_with(root.join("eXpress")));
        let instance = root.join("Instances").join("0000000000000011");
        let old = profile(&instance, HOME);
        assert!(another.as_os_str().len() < old.as_os_str().len());
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(profile_for(&root, 17, HOME), old);
        assert_eq!(profile_for(&root, 0, HOME), first);
        for dir in [old, instance.join("eXpress"), instance, root.join("Instances"), root] {
            std::fs::remove_dir(dir).unwrap();
        }
    }

    #[test]
    fn https_only_and_profiles_scoped() {
        for u in [
            "http://corp.express/",
            "https://guest:x@example.invalid",
            "file:///c:/",
            "https://corp.express/?auth=1",
            "https://corp.express/#login",
            LAB,
            "javascript:alert(1)",
        ] {
            assert!(canonical(u, false).is_none())
        }
        assert!(canonical(HOME, true).is_none());
        assert_eq!(canonical("https://CORP.express", false).unwrap(), HOME);
        assert_ne!(
            profile(Path::new("x"), HOME),
            profile(Path::new("x"), "https://other.example/")
        );
        assert!(trusted_origins("https://id.test https://sso.test:8443").is_some());
        assert!(trusted_origins("https://id.test/login").is_none());
    }
    #[test]
    fn events_are_narrow() {
        assert!(matches!(signal("mf:unread:7"), Some(Event::Unread(7))));
        for x in [
            "mf:unread:-1",
            "mf:unread:9999999999",
            "mf:open:file",
            "mf:login/",
        ] {
            assert!(signal(x).is_none())
        }
        assert!(is_login_path("https://example.test/#/auth/login?from=x"));
        assert!(!is_login_path("https://example.test/chat/login"));
    }
}
