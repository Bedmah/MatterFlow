use super::*;
use matterflow::{policy::Policy, updates};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Options {
    off: bool,
    preload: bool,
    last: u64,
    later: u64,
    skip: String,
}
enum ResultMsg {
    Ready(Option<(String, String)>),
    Failed,
}
type Job = (
    tokio::task::JoinHandle<()>,
    std::sync::mpsc::Receiver<ResultMsg>,
);
enum Progress {
    Bytes(u64, u64),
    Done(Result<updates::Ready, updates::Failure>),
}
#[derive(Default)]
enum Transfer {
    #[default]
    Idle,
    Loading(
        tokio::task::JoinHandle<()>,
        std::sync::mpsc::Receiver<Progress>,
        u64,
        u64,
    ),
    Ready(updates::Ready),
    Failed(updates::Failure),
}
impl Transfer {
    fn stop(&mut self) {
        if let Transfer::Loading(job, ..) = std::mem::take(self) {
            job.abort()
        }
    }
    fn percent(&self) -> Option<u64> {
        if let Self::Loading(_, _, n, total) = self
            && *total > 0
        {
            Some(100 * n / total)
        } else {
            None
        }
    }
}
// Draft snapshots intentionally exclude attachment bytes. A temporary
// session (or a locked snapshot) cannot retain text either.
fn work_at_risk(s: &Controller) -> bool {
    let c = &s.chat;
    c.attached.values().any(|files| !files.is_empty())
        || c.outbox.values().any(|p| p.file.as_ref().is_some_and(|files| !files.is_empty()))
        || c.desk.dialog.as_ref().is_some_and(|d| d.post.message != d.original)
        || ((!s.saved_ok || s.isolated || c.draft_storage_blocked() || s.error == Some(Error::DraftStorage))
            && (!c.outbox.is_empty() || c.drafts.entries().next().is_some() || !c.drafts.1.is_empty()))
}
fn busy(s: &Controller) -> bool {
    s.form.busy
        || s.delivery_busy()
        || s.transfer.busy_update()
        || s.relay.busy_update()
        || [
            "download",
            "upload",
            "submit",
            "send",
            "worksave",
            "change",
            "pick",
            "clipboard",
            "photo",
            "schedule",
        ]
        .iter()
        .any(|k| s.running(k))
}
pub(crate) struct Manager {
    transfer: Transfer,
    blocked: bool,
    work_warning: bool,
    accept_loss: bool,
    restart: bool,
    installing: Option<std::process::Child>,
    auto_attempt: Option<String>,
    cleaned: bool,
    rolled_back: bool,
    opts: Options,
    policy: Policy,
    enabled: bool,
    read_at: Option<Instant>,
    job: Option<Job>,
    offer: Option<(String, String)>,
    link_error: Option<String>,
    manual: bool,
    status: u8,
    next_check: u64,
    #[cfg(feature = "lab")]
    pub captured: Option<String>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[cfg(any(feature = "lab", test))]
fn next_fixture_version() -> String {
    format!("{}.{}.{}", env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH").parse::<u64>().unwrap() + 1)
}

impl Manager {
    pub fn new(enabled: bool) -> Self {
        let policy = Policy::read();
        let opts = if enabled {
            updates::local()
                .ok()
                .and_then(|d| std::fs::read(d.join("updates.json")).ok())
                .and_then(|s| serde_json::from_slice(&s).ok())
                .unwrap_or_default()
        } else {
            Options::default()
        };
        Self {
            opts,
            transfer: Transfer::Idle,
            blocked: false,
            work_warning: false,
            accept_loss: false,
            restart: false,
            installing: None,
            auto_attempt: None,
            cleaned: false,
            rolled_back: enabled
                && std::env::args_os()
                    .nth(1)
                    .is_some_and(|s| s == "--update-failed"),
            policy,
            enabled,
            read_at: None,
            job: None,
            offer: None,
            link_error: None,
            manual: false,
            status: 0,
            next_check: 0,
            #[cfg(feature = "lab")]
            captured: None,
        }
    }
    fn save(&self) {
        if self.enabled
            && let Ok(dir) = updates::local()
            && std::fs::create_dir_all(&dir).is_ok()
            && let Ok(data) = serde_json::to_vec(&self.opts)
        {
            let _ = std::fs::write(dir.join("updates.json"), data);
        }
    }
    fn cancel(&mut self) {
        if let Some((job, _)) = self.job.take() {
            job.abort()
        }
        self.status = 0;
    }
    fn start(&mut self, s: &Controller, ctx: &Context, manual: bool) {
        if matches!(self.transfer, Transfer::Loading(..) | Transfer::Ready(_))
            || !self.enabled
            || self.job.is_some()
            || !self.policy.updates
            || !Policy::read().updates
        {
            return;
        }
        self.manual = manual;
        self.status = 0;
        self.link_error = None;
        // A cancelled or failed attempt must not postpone checks for a day.
        self.next_check = now() + 300;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let job = s.rt.spawn(async move {
            let msg = updates::check()
                .await
                .map(ResultMsg::Ready)
                .unwrap_or(ResultMsg::Failed);
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
        self.job = Some((job, rx));
    }
    pub fn tick(&mut self, ctx: &Context, s: &mut Controller, d: &mut services::Services) {
        if !self.enabled {
            return;
        }
        if self
            .read_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.read_at = Some(Instant::now());
            self.policy = Policy::read();
            s.restrict_site(&self.policy);
            for n in d.natives.values_mut() {
                n.state.restrict_site(&self.policy);
            }
            for a in &d.cfg.accounts {
                if (!self.policy.allows(&a.url)
                    || express::trusted_origins(&a.trusted)
                        .is_none_or(|v| v.iter().any(|u| !self.policy.trusts(u))))
                    && let Some(w) = d.webs.get_mut(&a.id)
                    && w.active()
                {
                    w.stop(express::Phase::Blocked)
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
        if !self.cleaned {
            self.cleaned = true;
            s.rt.spawn(async {
                tokio::time::sleep(Duration::from_secs(12)).await;
                let _ = tokio::task::spawn_blocking(updates::cleanup).await;
            });
        }
        if self.rolled_back {
            let response = kit::modal("rollback-notice").show(ctx, |ui| {
                ui.set_width(310.);
                ui.label(title("Обновление не завершено", 17.));
                ui.label(format!(
                    "Запущена прежняя версия {}. Проверьте обновления позже.",
                    env!("CARGO_PKG_VERSION")
                ));
                if ui.button("Понятно").clicked() {
                    self.rolled_back = false;
                }
            });
            if response.should_close() {
                self.rolled_back = false;
            }
        }
        // Keep the client alive until the verified installer has checked the
        // destination, policy and setup lock and sends its normal shutdown IPC.
        if let Some(child) = &mut self.installing {
            match child.try_wait() {
                Ok(None) => {
                    kit::modal("upgrade-launch").show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Подготовка обновления…");
                        });
                    });
                    ctx.request_repaint_after(Duration::from_millis(150));
                    return;
                }
                result => {
                    self.installing = None;
                    let code = result.ok().flatten().and_then(|v| v.code());
                    self.transfer = Transfer::Failed(match code {
                        Some(1625) => updates::Failure::Policy,
                        Some(1638 | 1633) => updates::Failure::Manual,
                        _ => updates::Failure::Launch,
                    });
                }
            }
        }
        self.poll_install(ctx, s, d);
        if !self.policy.updates {
            self.cancel();
            self.offer = None;
            self.link_error = None;
            return;
        }
        if let Some((_, rx)) = &self.job {
            match rx.try_recv() {
                Ok(msg) => {
                    self.job = None;
                    self.complete(msg, now());
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.cancel();
                    self.status = 2;
                }
                _ => {}
            }
        }
        if self.opts.preload
            && !self.opts.off
            && self.policy.in_app_updates
            && matches!(self.transfer, Transfer::Idle)
            && self.job.is_none()
            && let Some(v) = self.available().map(str::to_string)
            && self.auto_attempt.as_ref() != Some(&v)
        {
            self.auto_attempt = Some(v.clone());
            self.begin(s, ctx, &v);
        }
        if self.due(now()) {
            self.start(s, ctx, false)
        }
    }
    fn due(&self, at: u64) -> bool {
        self.enabled
            && self.policy.updates
            && self.job.is_none()
            && !self.opts.off
            && (at >= self.next_check || self.next_check > at.saturating_add(3600))
            && at >= self.opts.later
    }
    fn complete(&mut self, msg: ResultMsg, at: u64) {
        let ResultMsg::Ready(result) = msg else {
            self.status = 2;
            self.next_check = at + 300;
            return;
        };
        if self.offer.as_ref().map(|p| &p.0) != result.as_ref().map(|p| &p.0) {
            self.transfer.stop();
            self.auto_attempt = None;
        }
        self.opts.last = at;
        self.next_check = at + 3600;
        self.save();
        self.status = if result.is_none() { 1 } else { 0 };
        self.offer =
            result.filter(|(v, _)| self.manual || self.opts.skip != *v && at >= self.opts.later);
    }
    #[cfg(any(feature = "lab", test))]
    #[allow(dead_code)]
    pub fn fixture(&mut self) {
        assert!(!self.enabled);
        self.offer = Some((next_fixture_version(), String::new()));
        self.policy.updates = true;
        self.policy.in_app_updates = true;
    }
    pub fn available(&self) -> Option<&str> {
        let (v, _) = self.offer.as_ref()?;
        (self.policy.updates
            && updates::parse(v)? > updates::parse(env!("CARGO_PKG_VERSION"))?
            && self.opts.skip != *v
            && self.opts.later <= now())
        .then_some(v)
    }
    pub fn permitted(&self) -> bool {
        (self.enabled || cfg!(feature = "lab") && self.available().is_some()) && self.policy.updates
    }
    pub fn check(&mut self, s: &Controller, ctx: &Context) {
        self.start(s, ctx, true)
    }
    pub fn invalidate_policy(&mut self) {
        self.read_at = None
    }
    fn browse(&mut self, v: &str) {
        let Some(url) = updates::release(v) else {
            return;
        };
        if !self.policy.updates || !Policy::read().updates {
            self.invalidate_policy();
            return;
        }
        self.link_error = None;
        #[cfg(feature = "lab")]
        if !self.enabled {
            self.captured = Some(url);
            return;
        }
        if !self.enabled {
            return;
        }
        // Only an explicit user gesture reaches this call. No executable or arguments come from the server.
        let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
        let null = std::ptr::null();
        let result = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                null,
                wide.as_ptr(),
                null,
                null,
                1,
            )
        };
        if result as isize <= 32 {
            self.link_error = Some(url);
        }
    }
    pub fn visit(&mut self, expected: &str) -> bool {
        if self.available() != Some(expected) {
            return false;
        }
        self.browse(expected);
        self.link_error.is_some()
    }
    fn begin(&mut self, s: &Controller, ctx: &Context, v: &str) {
        if !self.enabled
            || !self.policy.in_app_updates
            || !Policy::read().in_app_updates
            || self.job.is_some()
            || self.offer.as_ref().is_none_or(|(version, _)| version != v)
            || !matches!(self.transfer, Transfer::Idle | Transfer::Failed(_))
        {
            return;
        }
        if protocol::install_stamp().is_none() {
            self.transfer = Transfer::Failed(updates::Failure::Manual);
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let v = v.to_owned();
        let task = s.rt.spawn(async move {
            let result = updates::download(&v, |n, total| {
                let _ = tx.send(Progress::Bytes(n, total));
                ctx.request_repaint();
            })
            .await;
            let _ = tx.send(Progress::Done(result));
            ctx.request_repaint();
        });
        self.transfer = Transfer::Loading(task, rx, 0, 0);
    }
    fn poll_install(&mut self, ctx: &Context, s: &Controller, d: &mut services::Services) {
        if !self.policy.in_app_updates {
            self.transfer.stop();
            self.restart = false;
            return;
        }
        if let Transfer::Loading(_, rx, n, total) = &mut self.transfer {
            loop {
                match rx.try_recv() {
                    Ok(Progress::Bytes(a, b)) => {
                        *n = a;
                        *total = b;
                    }
                    Ok(Progress::Done(result)) => {
                        self.transfer = match result {
                            Ok(pkg) => Transfer::Ready(pkg),
                            Err(e) => Transfer::Failed(e),
                        };
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.transfer = Transfer::Failed(updates::Failure::Network);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        self.blocked = matches!(self.transfer, Transfer::Ready(_))
            && (busy(s) || d.natives.values().any(|n| busy(&n.state)));
        self.work_warning = matches!(self.transfer, Transfer::Ready(_))
            && (work_at_risk(s) || d.natives.values().any(|n| work_at_risk(&n.state)));
        if !self.work_warning || self.blocked {
            self.accept_loss = false;
        }
        if std::mem::take(&mut self.restart)
            && !self.blocked
            && (!self.work_warning || self.accept_loss)
            && !d.quit
            && let Transfer::Ready(pkg) = &mut self.transfer
            && let Some((v, _)) = &self.offer
        {
            if protocol::install_stamp().is_none() {
                self.transfer = Transfer::Failed(updates::Failure::Manual);
                return;
            }
            match pkg.launch(v) {
                Ok(child) => {
                    self.installing = Some(child);
                    ctx.request_repaint();
                }
                Err(e) => self.transfer = Transfer::Failed(e),
            }
        }
    }
    fn actions(&mut self, ui: &mut Ui, l: Lang, s: &Controller, v: &str, popup: bool) {
        let t = |a, b| l.t(a, b);
        use updates::Failure::{Disk, Launch, Manual, Network, Policy as PolicyFailure, Untrusted};
        if !self.policy.in_app_updates {
            ui.label(small(t(
                "Встроенную установку отключила организация.",
                "In-app installation disabled by your organization.",
            )));
        } else if matches!(self.transfer, Transfer::Loading(..)) {
            let p = self.transfer.percent();
            let caption = match p {
                None => t("Проверяем выпуск…", "Checking release…").to_owned(),
                Some(100) => t("Проверяем файл…", "Verifying package…").to_owned(),
                Some(n) => format!("{} · {n}%", t("Загрузка", "Downloading")),
            };
            ui.add(ProgressBar::new(p.unwrap_or(0) as f32 / 100.).text(caption));
            if kit::command(
                ui,
                "x",
                t("Отменить загрузку", "Cancel download"),
                false,
                false,
            )
            .clicked()
            {
                self.transfer.stop();
                self.auto_attempt = Some(v.to_owned());
            }
        } else if matches!(self.transfer, Transfer::Ready(_)) {
            if self.blocked {
                ui.label(small(t(
                    "Завершите отправку сообщений и передачу файлов во всех аккаунтах.",
                    "Finish sending messages and transferring files in all accounts.",
                )));
            }
            if self.work_warning && !self.blocked {
                ui.label(small(t(
                    "При перезапуске могут пропасть несохранённые черновики или вложения. Проверьте все аккаунты.",
                    "Unsaved drafts or attachments may be lost on restart. Check all accounts.",
                )));
                ui.checkbox(&mut self.accept_loss, t(
                    "Продолжить без сохранения",
                    "Continue without saving",
                ));
            }
            if ui
                .add_enabled_ui(!self.blocked && (!self.work_warning || self.accept_loss), |ui| {
                    kit::row(
                        ui,
                        "refresh-cw",
                        t("Перезапустить и обновить", "Restart and update"),
                        t("Файл проверен", "Package verified"),
                    )
                })
                .inner
                .clicked()
            {
                self.restart = true;
                ui.ctx().request_repaint();
                if popup {
                    ui.close()
                }
            }
            if ui
                .small_button(t("Отменить обновление", "Cancel update"))
                .clicked()
            {
                self.transfer.stop();
            }
        } else {
            if let Transfer::Failed(reason) = self.transfer {
                let msg = match reason {
                    Network => t(
                        "Не удалось получить файлы релиза. Проверьте сеть и наличие подписанного выпуска.",
                        "Could not retrieve the signed release. Check your connection and release files.",
                    ),
                    Untrusted => t(
                        "Подпись или содержимое не совпадает. Установка заблокирована.",
                        "Signature or content mismatch. Installation blocked.",
                    ),
                    Manual => t(
                        "Для этой версии или установки требуется ручное обновление.",
                        "This version or installation requires a manual update.",
                    ),
                    Disk => t(
                        "Не удалось сохранить файл. Проверьте свободное место и права.",
                        "Could not save the file. Check free space and permissions.",
                    ),
                    PolicyFailure => t(
                        "Обновление ограничено политикой организации.",
                        "Update blocked by policy.",
                    ),
                    Launch => t(
                        "Не удалось запустить установщик.",
                        "Could not start the installer.",
                    ),
                };
                ui.colored_label(
                    if reason == Manual {
                        dim_color()
                    } else {
                        bad_color()
                    },
                    msg,
                );
            }
            let can = !matches!(self.transfer, Transfer::Failed(Manual | PolicyFailure))
                && self.job.is_none();
            let action = ui
                .add_enabled_ui(can, |ui| {
                    kit::row(
                        ui,
                        "arrow-down",
                        t("Обновить", "Update"),
                        t(
                            "Скачать и установить в MatterFlow",
                            "Download and install in MatterFlow",
                        ),
                    )
                })
                .inner;
            qa_rect(ui, s, "qa_upgrade_install", action.rect);
            if action.clicked() {
                self.begin(s, ui.ctx(), v)
            }
        }
        ui.separator();
        let git = kit::row(
            ui,
            "external-link",
            t("Открыть GitHub", "Open GitHub"),
            t(
                "Страница релиза для ручной установки",
                "Release page for manual installation",
            ),
        );
        qa_rect(ui, s, "qa_upgrade_github", git.rect);
        if git.clicked() {
            self.browse(v);
            if popup && self.link_error.is_none() {
                ui.close()
            }
        }
        if let Some(url) = &self.link_error {
            ui.label(t("Браузер не открылся", "Could not open browser"));
            if ui.button(t("Скопировать ссылку", "Copy link")).clicked() && Policy::read().updates
            {
                ui.ctx().copy_text(url.clone())
            }
        }
    }
    pub fn header(&mut self, ui: &mut Ui, l: Lang, s: &Controller, compact: bool) {
        let Some(v) = self.available().map(str::to_owned) else {
            return;
        };
        let label = match &self.transfer {
            Transfer::Loading(..) => self
                .transfer
                .percent()
                .map(|n| format!("↓ {n}%"))
                .unwrap_or_else(|| l.t("Проверка…", "Checking…").into()),
            Transfer::Ready(_) => l.t("Установить", "Install").to_owned(),
            Transfer::Failed(_) => l.t("Обновление · !", "Update · !").to_owned(),
            _ => format!("{} {v}", l.t("Обновить", "Update")),
        };
        let b = if compact {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 26.;
                ui.spacing_mut().button_padding = vec2(2., 2.);
                let short = match self.transfer.percent() {
                    Some(n) => format!("{n}%"),
                    _ if matches!(self.transfer, Transfer::Ready(_)) => "✓".into(),
                    _ => "↓".into(),
                };
                ui.add_sized([42., 26.], primary(&short))
            })
            .inner
        } else {
            ui.add(primary(&label))
        }
        .on_hover_text(format!("MatterFlow {} → {v}", env!("CARGO_PKG_VERSION")));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        qa_rect(ui, s, "qa_upgrade", b.rect);
        Popup::menu(&b)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(344_f32.min(ui.ctx().content_rect().width() - 28.).max(216.));
                kit::section(ui, &format!("MatterFlow {v}"));
                self.actions(ui, l, s, &v, true);
            });
    }
    pub fn controls(&mut self, ui: &mut Ui, l: Lang, s: &Controller) {
        let t = |a, b| l.t(a, b);
        ui.separator();
        ui.label(title(
            concat!("MatterFlow ", env!("CARGO_PKG_VERSION"), " Beta"),
            16.,
        ));
        ui.label(small(t(
            "Неподписанная сборка · Windows x64",
            "Unsigned build · Windows x64",
        )));
        for (file, name) in [
            ("LICENSE", "MatterFlow · MIT"),
            (
                "THIRD_PARTY_NOTICES.txt",
                t("Лицензии компонентов", "Third-party notices"),
            ),
        ] {
            if ui.link(name).clicked()
                && let Ok(exe) = std::env::current_exe()
                && let Some(dir) = exe.parent()
                && let Some(os) = std::env::var_os("SystemRoot")
            {
                let path = dir.join(file);
                if path.is_file() {
                    let _ =
                        std::process::Command::new(PathBuf::from(os).join("System32/notepad.exe"))
                            .arg(path)
                            .spawn();
                } else {
                    self.status = 4
                }
            }
        }
        if self.status == 4 {
            ui.label(t(
                "Файл лицензий отсутствует рядом с программой",
                "Notices file missing beside the application",
            ));
        }
        if !self.enabled {
            ui.label(small(t("Проверка отключена на стенде", "Offline fixture")));
            return;
        }
        if !self.policy.updates {
            ui.label(t(
                "Обновления предоставляет организация. Обращения к GitHub запрещены.",
                "Updates provided by your organization. GitHub access disabled.",
            ));
            return;
        }
        let mut auto = !self.opts.off;
        if kit::toggle(
            ui,
            &mut auto,
            t(
                "Проверять при запуске и каждый час",
                "Check at startup and hourly",
            ),
        )
        .changed()
        {
            self.opts.off = !auto;
            if !auto {
                self.cancel()
            } else {
                self.next_check = 0;
            }
            self.save()
        }
        if self.policy.in_app_updates
            && auto
            && kit::toggle(
                ui,
                &mut self.opts.preload,
                t(
                    "Скачивать в фоне · установка по подтверждению",
                    "Download in background · confirm installation",
                ),
            )
            .changed()
        {
            self.save();
        }
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                if ui.button(t("Отмена", "Cancel")).clicked() {
                    self.cancel()
                }
            });
            return;
        }
        if !matches!(self.transfer, Transfer::Ready(_) | Transfer::Loading(..))
            && ui
                .add(button(t("Проверить обновления", "Check for updates")))
                .clicked()
        {
            self.start(s, ui.ctx(), true)
        }
        match self.status {
            1 => {
                ui.label(t("Установлена актуальная версия", "Up to date"));
            }
            2 => {
                ui.colored_label(
                    bad_color(),
                    t(
                        "Не удалось проверить версию на GitHub.",
                        "Could not check the version on GitHub.",
                    ),
                );
            }
            _ => {}
        }
        if let Some((v, n)) = self.offer.clone()
            && (self.manual || self.available().is_some())
        {
            ui.label(title(format!("{} {v}", t("Доступна", "Available")), 16.));
            ui.label(n);
            self.actions(ui, l, s, &v, false);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(t("Напомнить завтра", "Remind tomorrow"))
                    .clicked()
                {
                    self.opts.later = now() + 86400;
                    self.save();
                    self.transfer.stop();
                    self.offer = None;
                    self.link_error = None;
                }
                if ui
                    .button(t("Пропустить эту версию", "Skip this version"))
                    .clicked()
                {
                    self.opts.skip = v;
                    self.save();
                    self.transfer.stop();
                    self.offer = None;
                    self.link_error = None;
                }
            });
        }
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.transfer.stop();
        self.cancel()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_transfers_and_cancel() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        assert!(!busy(&a.state));
        assert!(!work_at_risk(&a.state));
        *a.state.chat.drafts.text("room") = "unsaved".into();
        assert!(work_at_risk(&a.state));
        a.state.chat.drafts.clear("room");
        assert!(!work_at_risk(&a.state));
        a.state.qa_download();
        assert!(busy(&a.state));
        assert!(!Options::default().preload);
        let (_, rx) = std::sync::mpsc::channel();
        let task = a.state.rt.spawn(std::future::pending());
        let mut t = Transfer::Loading(task, rx, 700, 1400);
        assert_eq!(t.percent(), Some(50));
        t.stop();
        assert!(matches!(t, Transfer::Idle));
    }
    #[test]
    fn startup_retry_and_reminders() {
        let mut m = Manager::new(false);
        m.policy.updates = true;
        m.opts.last = now();
        m.enabled = true;
        assert!(m.due(now()));
        m.complete(ResultMsg::Failed, 1000);
        assert!(!m.due(1299));
        assert!(m.due(1300));
        m.opts.later = 1500;
        assert!(!m.due(1300));
        m.opts.off = true;
        assert!(!m.due(1500));
        m.enabled = false;
        m.complete(ResultMsg::Ready(None), 1600);
        assert_eq!(m.next_check, 5200);
    }
    #[test]
    fn shared_offer_and_policy() {
        let mut m = Manager::new(false);
        m.policy.updates = true;
        for version in [
            "0.0.8",
            "0.1.1",
            "0.1.5",
            updates::windows_version(include_str!("../../../versionall.txt")).unwrap(),
            env!("CARGO_PKG_VERSION"),
            "0.1.3/",
            "0.1",
            "1.1.1?x",
        ] {
            m.offer = Some((version.into(), String::new()));
            assert!(m.available().is_none());
        }
        let future = next_fixture_version();
        m.offer = Some((future.clone(), String::new()));
        assert_eq!(m.available(), Some(future.as_str()));
        m.opts.later = now() + 1800;
        assert!(m.available().is_none());
        m.opts.later = 0;
        m.opts.skip = future.clone();
        assert!(m.available().is_none());
        m.opts.skip.clear();
        m.policy.updates = false;
        assert!(m.available().is_none());
        assert!(!m.visit(&future));
        assert_eq!(
            updates::release("0.2.3").unwrap(),
            "https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.3"
        );
    }
}
