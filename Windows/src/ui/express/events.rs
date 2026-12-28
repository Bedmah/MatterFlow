//! COM callbacks only validate data or enqueue work. Native UI is shown after
//! returning from the event, never in a synchronous WebView2 callback.
use super::*;
use std::cell::Cell;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::core::{BOOL, PWSTR};

pub(super) fn read(get: impl FnOnce(*mut PWSTR) -> WinResult<()>) -> String {
    let mut out = PWSTR::null();
    let ok = get(&mut out).is_ok();
    let text = webview2_com::take_pwstr(out);
    if ok { text } else { String::new() }
}
#[cfg(feature = "lab")]
pub static RECEIVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "lab")]
pub static REPORTED_CLOSED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub struct Notice {
    inner: ICoreWebView2Notification,
    closed: Rc<Cell<bool>>,
    shown: Cell<bool>,
    token: i64,
    pub silent: bool,
    pub title: String,
    pub text: String,
    pub tag: String,
}
impl Notice {
    pub fn cancelled(&self) -> bool {
        self.closed.get()
    }
    pub fn shown(&self) {
        if !self.cancelled() && !self.shown.get() {
            self.shown.set(unsafe { self.inner.ReportShown().is_ok() });
        }
    }
    pub fn click(&self) {
        // A Shell click is evidence of display even when BALLOONSHOW was coalesced.
        self.shown();
        if self.shown.get() && !self.cancelled() {
            unsafe {
                // ReportClicked completes the notification. ReportClosed is for dismissal.
                if self.inner.ReportClicked().is_ok() {
                    self.closed.set(true);
                }
            }
        }
    }
    fn new(inner: ICoreWebView2Notification, tx: Dispatch) -> Self {
        #[cfg(feature = "lab")]
        {
            RECEIVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            println!("LAB received");
        }
        let closed = Rc::new(Cell::new(false));
        let flag = closed.clone();
        let mut token = 0;
        unsafe {
            let _ = inner.add_CloseRequested(
                &NotificationCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    flag.set(true);
                    tx.wake();
                    Ok(())
                })),
                &mut token,
            );
            let mut silent = BOOL::default();
            let _ = inner.IsSilent(&mut silent);
            let title = read(|out| inner.Title(out));
            let text = read(|out| inner.Body(out));
            let tag = read(|out| inner.Tag(out));
            Self {
                inner,
                closed,
                shown: Cell::new(false),
                token,
                silent: silent.as_bool(),
                title: title.chars().take(50).collect(),
                text: text.chars().take(180).collect(),
                tag: tag.chars().take(256).collect(),
            }
        }
    }
}
impl Drop for Notice {
    fn drop(&mut self) {
        unsafe {
            let _ = self.inner.remove_CloseRequested(self.token);
            // Suppressed and replaced notifications were never displayed.
            if self.shown.get() && !self.cancelled() {
                let _reported = self.inner.ReportClosed();
                #[cfg(feature = "lab")]
                if _reported.is_ok() {
                    println!("LAB ReportClosed");
                    REPORTED_CLOSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else {
                    println!(
                        "LAB ReportClosed HRESULT {:?}",
                        _reported.err().map(|e| e.code())
                    )
                }
            }
        }
    }
}
pub(super) struct Save(pub ICoreWebView2DownloadStartingEventArgs, pub bool);
impl Drop for Save {
    fn drop(&mut self) {
        if !self.1 {
            unsafe {
                let _ = self.0.SetCancel(true);
            }
        }
    }
}
pub(super) struct Deferred(pub ICoreWebView2Deferral);
impl Drop for Deferred {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Complete();
        }
    }
}

#[derive(Clone)]
pub(super) struct Rules {
    pub origin: String,
    pub trusted: Vec<String>,
    pub lab: bool,
    pub shortcuts: Rc<Cell<usize>>,
}
impl Rules {
    pub fn safe(&self, uri: &str) -> bool {
        if uri == "about:blank" {
            return true;
        }
        let Some(url) = parse_url(uri, self.lab, false) else {
            return false;
        };
        let origin = url.origin().ascii_serialization();
        let policy = matterflow::policy::Policy::read();
        policy.allows(&self.origin)
            && (self.origin == origin || self.trusted.contains(&origin) && policy.trusts(&origin))
    }
    fn main(&self, uri: &str) -> bool {
        parse_url(uri, self.lab, false).is_some_and(|url| {
            url.origin().ascii_serialization() == self.origin
                && matterflow::policy::Policy::read().allows(&self.origin)
        })
    }
}
pub(super) fn configure(
    c: &ICoreWebView2Controller,
    dispatch: &Dispatch,
    id: u32,
    rules: Rules,
) -> WinResult<(ICoreWebView2, bool)> {
    // All interfaces and callbacks are confined to the STA. Controller::Close
    // releases the associated event registrations. Closures hold only Weak queues.
    unsafe {
        let w = c.CoreWebView2()?;
        let settings = w.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsWebMessageEnabled(id == 0)?;
        settings.SetIsStatusBarEnabled(true)?;
        if let Ok(s) = settings.cast::<ICoreWebView2Settings4>() {
            s.SetIsPasswordAutosaveEnabled(false)?;
            s.SetIsGeneralAutofillEnabled(false)?;
        }
        if let Ok(ctl) = c.cast::<ICoreWebView2Controller4>() {
            ctl.SetAllowExternalDrop(true)?;
        }
        let mut t = 0;
        let tx = dispatch.clone();
        let policy = rules.clone();
        // WebView2 can report a generic network failure after we reject a bad
        // certificate. Correlate that notification with just this navigation.
        // Keep only an ephemeral origin fingerprint, never URL paths or queries.
        let origin_key = |uri: &str| {
            parse_url(uri, false, false).map(|url| {
                <[u8; 32]>::from(Sha256::digest(
                    url.origin().ascii_serialization().as_bytes(),
                ))
            })
        };
        let pending = Rc::new(Cell::new(None));
        let nav_start = pending.clone();
        w.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let dest = read(|p| a.Uri(p));
                    let mut nav = 0;
                    a.NavigationId(&mut nav)?;
                    nav_start.set(Some((nav, origin_key(&dest), None)));
                    if !policy.safe(&dest) {
                        a.SetCancel(true)?;
                        let mut user = BOOL::default();
                        a.IsUserInitiated(&mut user)?;
                        if user.as_bool()
                            && !matterflow::policy::Policy::read().restricted()
                            && parse_url(&dest, false, false).is_some()
                        {
                            tx.send(Event::External(dest))
                        } else {
                            tx.send(Event::Blocked)
                        }
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        // Block custom protocol launches, including links inside untrusted frames.
        w.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, a| {
                    if let Some(a) = a {
                        a.SetCancel(true)?
                    }
                    Ok(())
                })),
                &mut t,
            )?;
        let frames = rules.clone();
        w.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let u = read(|p| a.Uri(p));
                    if !matches!(u.as_str(), "about:blank" | "about:srcdoc")
                        && (!u.starts_with("https://")
                            || (matterflow::policy::Policy::read().restricted()
                                && !frames.safe(&u)))
                        && !u.starts_with("blob:")
                        && !u.starts_with("data:")
                    {
                        a.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let policy = rules.clone();
        let tx = dispatch.clone();
        w.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    a.SetHandled(true)?;
                    let dest = read(|p| a.Uri(p));
                    let mut user = BOOL::default();
                    a.IsUserInitiated(&mut user)?;
                    if policy.safe(&dest) {
                        let wait = Deferred(a.GetDeferral()?);
                        tx.send(Event::Popup(a, wait));
                    } else if user.as_bool()
                        && !matterflow::policy::Policy::read().restricted()
                        && parse_url(&dest, false, false).is_some()
                    {
                        tx.send(Event::External(dest))
                    } else {
                        tx.send(Event::Blocked)
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        w.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                // Web content may close its own popup, never the hosting account.
                if id != 0 {
                    tx.send(Event::Close(id));
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        let policy = rules.clone();
        w.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let dest = read(|p| a.Uri(p));
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    a.PermissionKind(&mut kind)?;
                    if !policy.main(&dest) {
                        if let Ok(a3) = a.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                            a3.SetSavesInProfile(false)?;
                        }
                        a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    } else if let Some(index) = super::PERMISSIONS.iter().position(|k| *k == kind) {
                        let wait = Deferred(a.GetDeferral()?);
                        if let Ok(opt) = a.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                            opt.SetSavesInProfile(false)?;
                        }
                        a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        tx.send(Event::Permission(super::Request {
                            args: a,
                            _wait: wait,
                            index,
                        }))
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        w.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let wait = Deferred(a.GetDeferral()?);
                    let name = read(|p| a.ResultFilePath(p));
                    let name = std::path::Path::new(&name)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .filter(|n| !n.contains([':', '/', '\\']))
                        .unwrap_or("download")
                        .to_owned();
                    tx.send(Event::Download(Save(a, false), wait, name));
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        w.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    a.ProcessFailedKind(&mut kind)?;
                    if matches!(
                        kind,
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                            | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    ) {
                        tx.send(if id == 0 {
                            Event::Crash
                        } else {
                            tx.send(Event::Warning(AccessProblem::Popup));
                            Event::Close(id)
                        });
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        // Keep WebView2 validation. Observe failures on permitted login origins
        // (including SSO popups), never store request URIs or grant exceptions.
        if let Ok(v) = w.cast::<ICoreWebView2_14>() {
            let tx = dispatch.clone();
            let policy = rules.clone();
            let nav_error = pending.clone();
            v.add_ServerCertificateErrorDetected(
                &ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, a| {
                    if let Some(a) = a {
                        a.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
                        let uri = read(|p| a.RequestUri(p));
                        if policy.safe(&uri) {
                            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                            a.ErrorStatus(&mut status)?;
                            let reason = AccessProblem::from_navigation(status, 0)
                                .unwrap_or(AccessProblem::Chain);
                            if let Some((nav, Some(origin), _)) = nav_error.get()
                                && origin_key(&uri) == Some(origin)
                            {
                                nav_error.set(Some((nav, Some(origin), Some(reason))));
                            }
                            tx.send(Event::Warning(reason));
                        }
                    }
                    Ok(())
                })),
                &mut t,
            )?;
        }
        if id != 0 {
            return Ok((w, false));
        }
        let tx = dispatch.clone();
        let shortcuts = rules.shortcuts.clone();
        c.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, a| {
                if let Some(a) = a {
                    let mut key = 0;
                    a.VirtualKey(&mut key)?;
                    let mut k = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    a.KeyEventKind(&mut k)?;
                    if k == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && GetKeyState(VK_CONTROL.0 as i32) < 0
                        && GetKeyState(VK_MENU.0 as i32) >= 0
                    {
                        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                        let cmd = match key {
                            187 | 107 => Event::Zoom(10),
                            189 | 109 => Event::Zoom(-10),
                            48 | 96 => Event::Zoom(0),
                            49..=57 if !shift && (key - 49) < shortcuts.get() as u32 => {
                                Event::Switch((key - 49) as usize)
                            }
                            68 if shift && shortcuts.get() > 0 => Event::Toggle,
                            _ => return Ok(()),
                        };
                        a.SetHandled(true)?;
                        tx.send(cmd);
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        let policy = rules.clone();
        w.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |s, _| {
                if let Some(s) = s {
                    let uri = read(|p| s.Source(p));
                    if policy.main(&uri) {
                        tx.send(
                            if is_login_path(&uri)
                                && (uri.ends_with("/session-expired") || uri.ends_with("/logout"))
                            {
                                Event::Signed(false)
                            } else if is_login_path(&uri) {
                                Event::LoginRoute
                            } else {
                                Event::Route
                            },
                        )
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        let policy = rules.clone();
        w.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |s, a| {
                if let (Some(s), Some(a)) = (s, a) {
                    let mut ok = BOOL::default();
                    a.IsSuccess(&mut ok)?;
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    a.WebErrorStatus(&mut status)?;
                    let mut http = 0;
                    if let Ok(a2) = a.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        let _ = a2.HttpStatusCode(&mut http);
                    }
                    let mut nav = 0;
                    a.NavigationId(&mut nav)?;
                    if let Some((current, _, reason)) = pending.get() {
                        if current != nav {
                            return Ok(());
                        }
                        pending.set(None);
                        if !ok.as_bool()
                            && http == 0
                            && let Some(reason) = reason
                        {
                            tx.send(Event::Access(reason));
                            return Ok(());
                        }
                    }
                    if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                        let uri = read(|p| s.Source(p));
                        if let Some(reason) = AccessProblem::from_navigation(status, http)
                            && !matches!(reason, AccessProblem::SignIn | AccessProblem::Denied)
                        {
                            tx.send(Event::Access(reason))
                        } else if policy.main(&uri) && http == 401 {
                            tx.send(Event::LoginRequired)
                        } else {
                            if let Some(reason) = AccessProblem::from_navigation(status, http) {
                                tx.send(Event::Warning(reason));
                            }
                            tx.send(Event::Loaded(ok.as_bool() && http < 400, policy.main(&uri)))
                        }
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        let policy = rules.clone();
        w.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |s, a| {
                if let (Some(s), Some(a)) = (s, a)
                    && policy.main(&read(|p| a.Source(p)))
                    && policy.main(&read(|p| s.Source(p)))
                {
                    let data = read(|p| a.TryGetWebMessageAsString(p));
                    if let Some(evt) = signal(&data) {
                        tx.send(evt)
                    }
                }
                Ok(())
            })),
            &mut t,
        )?;
        let tx = dispatch.clone();
        let notifications = if let Ok(v) = w.cast::<ICoreWebView2_24>() {
            v.add_NotificationReceived(
                &NotificationReceivedEventHandler::create(Box::new(move |_, a| {
                    if let Some(a) = a {
                        a.SetHandled(true)?;
                        let inner = a.Notification()?;
                        if rules.main(&read(|p| a.SenderOrigin(p))) {
                            tx.send(Event::Notice(Notice::new(inner, tx.clone())));
                        }
                    }
                    Ok(())
                })),
                &mut t,
            )
            .is_ok()
        } else {
            false
        };
        Ok((w, notifications))
    }
}
