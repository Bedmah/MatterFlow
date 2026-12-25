include!("install.rs");
use super::*;
use matterflow::{
    policy::Policy,
    updates::{self, INSTALLED, Published, UpdateError},
};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const INTERVAL: i64 = 15 * 60;
const RETRY: i64 = 5 * 60;

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Options {
    off: bool,
    background: bool,
    last: i64,
    published: String,
    skip: String,
    later: i64,
}

struct Job {
    handle: tokio::task::JoinHandle<()>,
    rx: Receiver<Result<Published, UpdateError>>,
    manual: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
pub(crate) struct Manager {
    enabled: bool,
    opts: Options,
    damaged: bool,
    install: Install,
    job: Option<Job>,
    next: i64,
    error: Option<UpdateError>,
    offer: Option<Published>,
    focused: bool,
    attempted: i64,
    startup: bool,
    settings_frame: Option<u64>,
    storage: Option<std::path::PathBuf>,
}

impl Manager {
    pub fn new(enabled: bool) -> Self {
        let storage = enabled.then(|| updates::local().ok()).flatten();
        let mut storage = storage;
        let mut damaged = false;
        let mut opts = Options::default();
        if let Some(dir) = storage.as_ref() {
            let path = dir.join("updates.json");
            match std::fs::read(&path) {
                Ok(data) => match serde_json::from_slice(&data) {
                    Ok(saved) => opts = saved,
                    Err(_) => {
                        let backup = dir.join(format!("updates.damaged-{}.json", now()));
                        if std::fs::hard_link(&path, backup).is_err() {
                            storage = None;
                        }
                        damaged = true;
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => {
                    storage = None;
                    damaged = true;
                }
            }
        }
        if damaged {
            opts.off = true;
        }
        Self {
            enabled,
            opts,
            damaged,
            install: Install::default(),
            job: None,
            next: 0,
            startup: true,
            settings_frame: None,
            storage,

            error: None,
            offer: None,
            focused: false,
            attempted: 0,
        }
    }
    fn save(&self) {
        if !self.enabled {
            return;
        }
        if let Some(dir) = self.storage.as_ref()
            && std::fs::create_dir_all(dir).is_ok()
            && let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && serde_json::to_writer(&mut tmp, &self.opts).is_ok()
        {
            let _ = tmp.persist(dir.join("updates.json"));
        }
    }
    pub fn available(&self) -> Option<&str> {
        self.offer.as_ref().map(|p| p.version.as_str())
    }
    pub fn invalidate_policy(&mut self) {
        self.install = Install::default();
        self.job = None;
        self.offer = None;
        self.error = None;
        self.next = 0;
        self.startup = true;
    }
    pub(super) fn check(&mut self, s: &Controller, ctx: &Context) {
        self.start(s, ctx, true)
    }
    fn start(&mut self, s: &Controller, ctx: &Context, manual: bool) {
        if let Some(job) = self.job.as_mut() {
            job.manual |= manual;
            return;
        }
        if !self.enabled || !Policy::read().updates {
            return;
        }
        self.attempted = now();
        let previous = self.opts.published.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let handle = s.rt.spawn(async move {
            let _ = tx.send(updates::check(&previous).await);
            ctx.request_repaint();
        });
        self.job = Some(Job { handle, rx, manual });
    }
    fn complete(&mut self, result: Result<Published, UpdateError>, manual: bool, at: i64) {
        let startup = std::mem::take(&mut self.startup);
        match result {
            Err(e) => {
                self.error = Some(e);
                self.next = at + if startup { 60 } else { RETRY };
            }
            Ok(info) => {
                self.error = None;
                // A push may still be propagating when the app launches.
                self.next = at
                    + if startup && !updates::newer(&info.version, INSTALLED) {
                        60
                    } else {
                        INTERVAL
                    };
                self.opts.last = at;

                self.opts.published = info.version.clone();
                let show = manual || (self.opts.skip != info.version && at >= self.opts.later);
                self.offer = (show && updates::newer(&info.version, INSTALLED)).then_some(info);
                self.save();
            }
        }
    }
    fn due(&self, at: i64, resumed: bool) -> bool {
        !self.opts.off
            && at >= self.opts.later
            && (at >= self.next
                || self.next > at + INTERVAL
                || (resumed && self.attempted > 0 && at.saturating_sub(self.attempted) >= RETRY))
    }
    pub fn tick(&mut self, ctx: &Context, s: &mut Controller, _d: &mut services::Services) {
        if !self.enabled {
            return;
        }
        self.install.tick(
            ctx,
            s,
            _d,
            self.offer.as_ref(),
            self.opts.background && !self.opts.off,
        );
        if !self.opts.off && self.job.is_none() {
            ctx.request_repaint_after(Duration::from_secs(
                (self.next.max(self.opts.later) - now()).clamp(2, 60) as u64,
            ));
        }
        let at = now();
        let focused = ctx.input(|i| i.focused);
        let resumed = focused && !self.focused;
        self.focused = focused;
        if let Some(job) = &self.job {
            let result = match job.rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Disconnected) => Err(UpdateError::Offline),
                Err(TryRecvError::Empty) => return,
            };
            let manual = job.manual;
            self.job = None;
            if Policy::read().updates {
                self.complete(result, manual, at)
            }
        } else if self.due(at, resumed) && Policy::read().updates {
            self.start(s, ctx, false)
        }
    }
    fn actions(&mut self, ui: &mut Ui, l: Lang, s: &Controller) {
        let Some(info) = self.offer.as_ref() else {
            return;
        };
        let t = |a, b| l.t(a, b);
        let v = info.version.clone();
        ui.label(title(format!("{} {v}", t("Доступна", "Available")), 16.));
        if !info.notes.is_empty() {
            ui.label(small(&info.notes));
        }
        let installer = info.download();
        self.install.controls(ui, l, &v, s);
        ui.hyperlink_to(
            t("Страница выпуска", "Release page"),
            format!("{}/releases/tag/macos-v{v}", updates::PROJECT),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(t("Напомнить завтра", "Remind tomorrow"))
                .clicked()
            {
                self.opts.later = now() + 86400;
                self.opts.skip.clear();
                self.offer = None;
                self.save();
            }
            if ui
                .button(t("Пропустить эту версию", "Skip this version"))
                .clicked()
            {
                self.opts.skip = v;
                self.opts.later = 0;
                self.offer = None;
                self.save();
            }
        });

        if let Some(pkg) = installer
            && self.offer.is_some()
        {
            ui.hyperlink_to(
                t(
                    "PKG для Intel и Apple Silicon",
                    "PKG for Intel and Apple Silicon",
                ),
                pkg,
            );
        }
    }

    pub fn header(&mut self, ui: &mut Ui, l: Lang, s: &Controller, compact: bool) -> bool {
        let Some(v) = self.available().map(str::to_owned) else {
            return false;
        };
        let label = format!("{} {v}", l.t("Обновить", "Update"));
        let hint = format!(
            "{} {}  →  {v}\n{}",
            l.t("Установлена", "Installed"),
            INSTALLED,
            l.t("Открыть обновление", "Open update")
        );
        let b = if compact {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 26.;
                ui.spacing_mut().button_padding.y = 2.;
                ui.add_sized([36., 26.], primary("↗").fill(BLUE))
            })
            .inner
        } else {
            ui.add(primary(&label).fill(BLUE))
        }
        .on_hover_text(hint);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &label));
        qa_rect(ui, s, "qa_upgrade", b.rect);
        if b.clicked() {
            if self.enabled && self.install.version.is_empty() {
                self.install.start(v, s, ui.ctx());
            }
            return true;
        }
        false
    }
    pub fn controls(&mut self, ui: &mut Ui, l: Lang, s: &Controller) {
        let t = |a, b| l.t(a, b);
        if !Policy::read().updates {
            ui.label(small(t(
                "Обновления отключены администратором",
                "Updates disabled by administrator",
            )));
            return;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        let opened = self
            .settings_frame
            .replace(frame)
            .is_none_or(|last| frame > last.saturating_add(1));
        let at = now();
        if opened
            && !self.opts.off
            && self.job.is_none()
            && at >= self.opts.later
            && (at < self.attempted || at - self.attempted >= 60)
        {
            self.start(s, ui.ctx(), false);
        }
        if self.damaged {
            ui.label(small(t("Не удалось прочитать updates.json. Автопроверка приостановлена. Проверьте настройки.","Could not read updates.json. Automatic checks paused. Review settings.")));
        }
        let mut auto = !self.opts.off;
        if kit::toggle(
            ui,
            &mut auto,
            t(
                "Проверять при запуске и каждые 15 минут",
                "Check at startup and every 15 minutes",
            ),
        )
        .clicked()
        {
            self.opts.off = !auto;
            self.damaged = self.storage.is_none();
            self.save();
            if auto {
                self.next = 0
            } else if self.job.as_ref().is_some_and(|j| !j.manual) {
                self.job = None
            }
        }
        if kit::toggle(
            ui,
            &mut self.opts.background,
            t(
                "Скачивать обновления в фоне",
                "Download updates in the background",
            ),
        )
        .clicked()
        {
            self.save();
        }
        let busy = self.job.is_some();
        let label = if busy {
            t("Проверяем GitHub…", "Checking GitHub…")
        } else {
            t("Проверить обновления", "Check for updates")
        };
        if ui.add_enabled(!busy, button(label)).clicked() {
            self.check(s, ui.ctx())
        }
        if let Ok(stamp) = jiff::Timestamp::from_second(self.opts.last)
            && self.opts.last > 0
        {
            ui.label(small(format!(
                "{} · {}",
                t("Последняя успешная проверка", "Last successful check"),
                planner::local_time(stamp.as_millisecond()).strftime("%d.%m.%Y %H:%M")
            )));
        }
        if !busy {
            if let Some(e) = self.error {
                ui.colored_label(
                    bad_color(),
                    match e {
                        UpdateError::Missing => t(
                            "Файл версий не найден на GitHub",
                            "Version file not found on GitHub",
                        ),
                        UpdateError::Invalid => t(
                            "Не удалось прочитать версию macOS",
                            "Invalid macOS version file",
                        ),
                        UpdateError::Offline => {
                            t("Не удалось связаться с GitHub", "Could not reach GitHub")
                        }
                        UpdateError::Stale => t(
                            "Резервная копия списка версий устарела",
                            "Fallback version list is outdated",
                        ),
                        UpdateError::Disabled => t("Проверка отключена", "Checks disabled"),
                    },
                );
            } else if self.offer.is_none() && self.opts.last > 0 {
                let status = if !updates::newer(&self.opts.published, INSTALLED) {
                    t("Обновлений нет", "Up to date")
                } else if self.opts.skip == self.opts.published {
                    t("Версия пропущена", "Version skipped")
                } else if self.opts.later > now() {
                    t("Напоминание отложено", "Reminder postponed")
                } else {
                    t("Последняя известная версия", "Last known version")
                };
                ui.label(small(format!("macOS {} · {status}", self.opts.published)));
            }
        }
        self.actions(ui, l, s);
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn fixture_stage(&mut self, mode: u8) {
        self.fixture();
        if mode == 1 {
            let (_tx, rx) = mpsc::channel();
            self.install.receive = Some(rx);
            self.install.progress.store(56, Ordering::Relaxed);
        } else if mode == 2 || mode == 5 {
            let dir = tempfile::tempdir().unwrap();
            if mode == 5 { std::fs::write(dir.path().join("update.pkg"), []).unwrap(); }
            self.install.ready = Some(dir);
        } else if mode == 3 {
            self.install.problem = Some(Problem::Invalid);
        }
    }
    #[cfg(test)]
    pub fn fixture(&mut self) {
        self.offer = Some(Published {
            version: "0.0.5".into(),
            asset: true,
            notes: String::new(),
        });
    }
}

#[test]
fn scheduling_and_reminders() {
    let mut m = Manager::new(false);
    let version = |v: &str| {
        Ok(Published {
            version: v.into(),
            asset: true,
            notes: String::new(),
        })
    };
    m.attempted = 100;
    m.complete(version("9.0.0"), false, 100);
    assert_eq!(m.available(), Some("9.0.0"));
    assert!(!m.due(399, true));
    assert!(m.due(400, true));
    assert!(!m.due(999, false));
    assert!(m.due(1000, false));
    m.complete(Err(UpdateError::Offline), false, 3700);
    assert_eq!(m.opts.last, 100);
    assert_eq!(m.available(), Some("9.0.0"));
    assert!(!m.due(3999, false));
    assert!(m.due(4000, false));
    m.opts.skip = "9.0.0".into();
    m.complete(version("9.0.0"), false, 4000);
    assert!(m.available().is_none());
    m.complete(version("9.0.0"), true, 4001);
    assert!(m.available().is_some());
    m.complete(version("9.0.1"), false, 8000);
    assert!(m.available().is_some());
    m.opts.later = 100000;
    assert!(!m.due(99999, true));
    assert!(m.due(100000, false));
    m.opts.off = true;
    assert!(!m.due(100000, true));
    m.invalidate_policy();
    assert!(m.available().is_none());
}

#[test]
fn startup_retries_once_when_first_response_is_old() {
    let mut m = Manager::new(false);
    assert!(m.due(100, false));
    let old = || {
        Ok(Published {
            version: INSTALLED.into(),
            asset: false,
            notes: String::new(),
        })
    };
    m.complete(old(), false, 100);
    assert!(!m.due(159, false));
    assert!(m.due(160, false));
    m.complete(
        Ok(Published {
            version: "9.0.0".into(),
            asset: false,
            notes: String::new(),
        }),
        false,
        160,
    );
    assert_eq!(m.available(), Some("9.0.0"));
    assert!(!m.due(220, false));
    m.complete(old(), false, 1060);
    assert!(m.available().is_none());
    assert_eq!(m.next, 1960);
}

#[test]
#[ignore = "contacts public GitHub without loading or writing the real profile"]
fn live_auto_start() {
    let ctx = Context::default();
    let mut app = App::new(&ctx, false);
    let mut m = Manager::new(false);
    m.enabled = true;
    let start = std::time::Instant::now();
    loop {
        let _ = ctx.run(RawInput::default(), |ctx| {
            m.tick(ctx, &mut app.state, &mut app.dock);
        });
        if m.opts.last > 0 || m.error.is_some() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(45));
        std::thread::sleep(Duration::from_millis(40));
    }
    assert!(m.error.is_none(), "{:?}", m.error);
    println!(
        "Automatic check: installed={INSTALLED} published={} offer={:?}",
        m.opts.published,
        m.available()
    );
    assert_eq!(
        m.available().is_some(),
        updates::newer(&m.opts.published, INSTALLED)
    );
}
