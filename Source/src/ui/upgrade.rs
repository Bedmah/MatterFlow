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
pub(crate) struct Manager {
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
        if !self.enabled || self.job.is_some() || !self.policy.updates || !Policy::read().updates {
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
        self.opts.last = at;
        self.next_check = at + 3600;
        self.save();
        self.status = if result.is_none() { 1 } else { 0 };
        self.offer =
            result.filter(|(v, _)| self.manual || self.opts.skip != *v && at >= self.opts.later);
    }
    #[cfg(feature = "lab")]
    #[allow(dead_code)]
    pub fn fixture(&mut self) {
        assert!(!self.enabled);
        self.offer = Some(("0.2.1".into(), String::new()));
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
    pub fn header(&mut self, ui: &mut Ui, l: Lang, s: &Controller, compact: bool) -> bool {
        let Some(v) = self.available().map(str::to_owned) else {
            return false;
        };
        let label = format!("{} {v} ↗", l.t("Скачать", "Download"));
        let hint = format!(
            "{} {}  →  {v}\n{}",
            l.t("Установлена", "Installed"),
            env!("CARGO_PKG_VERSION"),
            l.t("Открыть репозиторий на GitHub", "Open repository on GitHub")
        );
        let b = if compact {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 26.;
                ui.spacing_mut().button_padding.y = 2.;
                ui.add_sized([36., 26.], primary("↗"))
            })
            .inner
        } else {
            ui.add(primary(&label))
        }
        .on_hover_text(hint);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        qa_rect(ui, s, "qa_upgrade", b.rect);
        b.clicked() && self.visit(&v)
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
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                if ui.button(t("Отмена", "Cancel")).clicked() {
                    self.cancel()
                }
            });
            return;
        }
        if ui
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
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(primary(t("Скачать ↗", "Download ↗")))
                    .on_hover_text(t(
                        "Открыть репозиторий на GitHub",
                        "Open repository on GitHub",
                    ))
                    .clicked()
                {
                    self.browse(&v)
                }
                if let Some(url) = &self.link_error {
                    ui.label(t("Браузер не открылся", "Could not open browser"));
                    if ui.button(t("Скопировать ссылку", "Copy link")).clicked()
                        && Policy::read().updates
                    {
                        ui.ctx().copy_text(url.clone())
                    }
                }
                if ui
                    .button(t("Напомнить завтра", "Remind tomorrow"))
                    .clicked()
                {
                    self.opts.later = now() + 86400;
                    self.save();
                    self.offer = None;
                    self.link_error = None;
                }
                if ui
                    .button(t("Пропустить эту версию", "Skip this version"))
                    .clicked()
                {
                    self.opts.skip = v;
                    self.save();
                    self.offer = None;
                    self.link_error = None;
                }
            });
        }
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.cancel()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
            include_str!("../../../version.txt").trim_end(),
            env!("CARGO_PKG_VERSION"),
            "0.1.3/",
            "0.1",
            "1.1.1?x",
        ] {
            m.offer = Some((version.into(), String::new()));
            assert!(m.available().is_none());
        }
        m.offer = Some(("0.2.1".into(), String::new()));
        assert_eq!(m.available(), Some("0.2.1"));
        m.opts.later = now() + 1800;
        assert!(m.available().is_none());
        m.opts.later = 0;
        m.opts.skip = "0.2.1".into();
        assert!(m.available().is_none());
        m.opts.skip.clear();
        m.policy.updates = false;
        assert!(m.available().is_none());
        assert!(!m.visit("0.2.1"));
        assert_eq!(
            updates::release("0.2.1").unwrap(),
            "https://github.com/Bedmah/MatterFlow"
        );
    }
}
