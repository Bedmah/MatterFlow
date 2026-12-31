use std::io::{BufRead, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy)]
enum Problem {
    Network,
    Invalid,
    Space,
    Permissions,
    Transfer,
}
impl Problem {
    fn label(self, l: Lang) -> &'static str {
        match self {
            Self::Network => l.t(
                "Ошибка загрузки. Проверьте сеть или скачайте PKG.",
                "Download failed. Check the network or use the PKG.",
            ),
            Self::Invalid => l.t(
                "Проверка обновления не пройдена. Установка отменена.",
                "Update verification failed. Installation cancelled.",
            ),
            Self::Space => l.t(
                "Не удалось записать обновление. Проверьте свободное место.",
                "Could not save update. Check available disk space.",
            ),
            Self::Permissions => l.t(
                "Используйте PKG для установки с правами администратора.",
                "Use the PKG for installation with administrator privileges.",
            ),
            Self::Transfer => l.t(
                "Дождитесь завершения передачи файлов.",
                "Wait for file transfers to finish.",
            ),
        }
    }
}
type ResultJob<T> = std::result::Result<T, Problem>;
fn helper(dir: &tempfile::TempDir, v: &str, mode: &str) -> ResultJob<Command> {
    let exe = std::env::current_exe().map_err(|_| Problem::Invalid)?;
    let mut cmd = Command::new(exe.with_file_name("MFUpdate"));
    cmd.arg(mode).arg(dir.path()).arg(v).stderr(Stdio::null());
    Ok(cmd)
}
fn needs_installer() -> bool {
    unsafe extern "C" {
        fn mf_needs_installer() -> bool;
    }
    unsafe { mf_needs_installer() }
}
async fn download(v: String, progress: Arc<AtomicU8>) -> ResultJob<tempfile::TempDir> {
    use tokio::io::AsyncWriteExt;
    if !updates::newer(&v, INSTALLED) || !Policy::read().updates {
        return Err(Problem::Invalid);
    }
    let dir = tempfile::Builder::new()
        .prefix("MatterFlow-update-")
        .tempdir()
        .map_err(|_| Problem::Space)?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .user_agent("MatterFlow-Updates")
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() <= 3
                && matches!(
                    a.url().host_str(),
                    Some(
                        "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                            | "github.com"
                    )
                )
                && a.url().scheme() == "https"
            {
                a.follow()
            } else {
                a.stop()
            }
        }))
        .build()
        .map_err(|_| Problem::Network)?;
    let pkg = needs_installer();
    let asset = if pkg {
        "universal.pkg"
    } else {
        "macos-update.zip"
    };
    let base = format!(
        "{}/releases/download/macos-v{v}/MatterFlow-{v}-{asset}",
        updates::PROJECT
    );
    for (suffix, name, limit) in [
        (".sig", "update.sig", 1024u64),
        (
            "",
            if pkg { "update.pkg" } else { "update.zip" },
            256 * 1024 * 1024,
        ),
    ] {
        let mut response = client
            .get(format!("{base}{suffix}"))
            .send()
            .await
            .map_err(|_| Problem::Network)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(Problem::Network);
        }
        let total = response.content_length().unwrap_or(limit);
        if total == 0 || total > limit {
            return Err(Problem::Invalid);
        }
        let mut file = tokio::fs::File::create(dir.path().join(name))
            .await
            .map_err(|_| Problem::Space)?;
        let mut size = 0u64;
        while let Some(bytes) = response.chunk().await.map_err(|_| Problem::Network)? {
            size += bytes.len() as u64;
            if size > total {
                return Err(Problem::Invalid);
            }
            file.write_all(&bytes).await.map_err(|_| Problem::Space)?;
            if suffix.is_empty() {
                progress.store((size * 100 / total) as u8, Ordering::Relaxed)
            }
        }
        file.flush().await.map_err(|_| Problem::Space)?;
    }
    tokio::task::spawn_blocking(move || {
        match helper(&dir, &v, if pkg { "verify-pkg" } else { "verify" })?
            .status()
            .map_err(|_| Problem::Invalid)?
            .code()
        {
            Some(0) => Ok(dir),
            Some(4) => Err(Problem::Space),
            Some(5) => Err(Problem::Permissions),
            _ => Err(Problem::Invalid),
        }
    })
    .await
    .map_err(|_| Problem::Invalid)?
}
fn prepare(dir: tempfile::TempDir, v: String) -> ResultJob<ChildStdin> {
    let mut child = helper(
        &dir,
        &v,
        if dir.path().join("update.pkg").exists() {
            "install-pkg"
        } else {
            "install"
        },
    )?
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .map_err(|_| Problem::Invalid)?;
    let mut line = String::new();
    let mut out = std::io::BufReader::new(child.stdout.take().ok_or(Problem::Invalid)?);
    let input = child.stdin.take().ok_or(Problem::Invalid)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    out.read_line(&mut line).map_err(|_| Problem::Invalid)?;
    if line != "READY\n" {
        return Err(Problem::Invalid);
    }
    Ok(input)
}
fn busy(s: &Controller) -> bool {
    s.running("download")
        || s.relay.busy_update()
        || s.transfer.busy()
        || s.delivery_busy()
        || s.running("worksave")
        || s.running("clipboard")
}
fn work_at_risk(s: &Controller) -> bool {
    let c = &s.chat;
    c.volatile_work()
        || ((!s.saved_ok
            || s.isolated
            || c.draft_storage_blocked()
            || s.error == Some(matterflow::api::Error::DraftStorage))
            && (!c.outbox.is_empty()
                || c.drafts.entries().any(|(_, t)| !t.is_empty())
                || !c.drafts.1.is_empty()))
}
#[derive(Default)]
struct Install {
    version: String,
    progress: Arc<AtomicU8>,
    task: Option<tokio::task::JoinHandle<()>>,
    receive: Option<Receiver<ResultJob<tempfile::TempDir>>>,
    ready: Option<tempfile::TempDir>,
    restart: bool,
    risk: bool,
    accepted: bool,
    staging: Option<Receiver<ResultJob<ChildStdin>>>,
    problem: Option<Problem>,
}
impl Drop for Install {
    fn drop(&mut self) {
        if let Some(job) = self.task.take() {
            job.abort()
        }
    }
}
impl Install {
    fn start(&mut self, v: String, s: &Controller, ctx: &Context) {
        if self.task.is_some() || self.staging.is_some() || !Policy::read().updates {
            return;
        }
        *self = Self::default();
        self.version = v.clone();
        let progress = self.progress.clone();
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        self.receive = Some(rx);
        self.task = Some(s.rt.spawn(async move {
            let _ = tx.send(download(v, progress).await);
            repaint.request_repaint();
        }));
    }
    fn tick(
        &mut self,
        ctx: &Context,
        s: &Controller,
        d: &mut services::Services,
        offer: Option<&Published>,
        auto: bool,
    ) {
        let Some(info) = offer.filter(|_| Policy::read().updates) else {
            if !self.version.is_empty() {
                *self = Self::default()
            }
            return;
        };
        if !self.version.is_empty() && self.version != info.version {
            *self = Self::default()
        }
        if auto && self.version.is_empty() && info.asset {
            self.start(info.version.clone(), s, ctx)
        }
        if let Some(rx) = &self.receive {
            let r = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => Err(Problem::Network),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(250));
                    return;
                }
            };
            self.receive = None;
            self.task = None;
            match r {
                Ok(dir) => self.ready = Some(dir),
                Err(e) => self.problem = Some(e),
            }
        }
        self.risk = (self.ready.is_some() || self.staging.is_some())
            && (work_at_risk(s) || d.natives.values().any(|n| work_at_risk(&n.state)));
        if !self.risk {
            self.accepted = false;
        }
        if self.risk && !self.accepted && self.staging.is_none() {
            self.restart = false;
            return;
        }
        if !self.restart && self.staging.is_none() {
            return;
        }
        if (self.risk && !self.accepted) || busy(s) || d.natives.values().any(|n| busy(&n.state)) {
            self.restart = false;
            self.staging = None;
            self.problem = Some(Problem::Transfer);
            return;
        }
        if std::mem::take(&mut self.restart)
            && let Some(dir) = self.ready.take()
        {
            let (tx, rx) = mpsc::channel();
            let version = self.version.clone();
            let repaint = ctx.clone();
            self.staging = Some(rx);
            s.rt.spawn_blocking(move || {
                let _ = tx.send(prepare(dir, version));
                repaint.request_repaint();
            });
        }
        if let Some(rx) = &self.staging {
            let r = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => Err(Problem::Invalid),
                Err(TryRecvError::Empty) => return,
            };
            self.staging = None;
            if let Ok(mut input) = r
                && input.write_all(b"COMMIT\n").is_ok()
            {
                d.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                self.problem = Some(Problem::Invalid)
            }
        }
    }
    fn controls(&mut self, ui: &mut Ui, l: Lang, v: &str, s: &Controller) {
        if let Some(e) = self.problem {
            ui.label(small(e.label(l)));
        }
        if self.receive.is_some() {
            let n = self.progress.load(Ordering::Relaxed);
            ui.add(ProgressBar::new(n as f32 / 100.).show_percentage());
            if ui
                .button(l.t("Отменить загрузку", "Cancel download"))
                .clicked()
            {
                *self = Self::default();
                self.version = v.into();
            }
        } else if self.staging.is_some() {
            ui.label(l.t("Подготовка установки…", "Preparing installation…"));
        } else if self.ready.is_some() {
            let label = if self
                .ready
                .as_ref()
                .is_some_and(|dir| dir.path().join("update.pkg").exists())
            {
                ui.label(small(l.t("MatterFlow закроется. Подтвердите установку в macOS, затем откройте приложение.", "MatterFlow will close. Confirm installation in macOS, then reopen the app.")));
                l.t("Открыть установщик macOS", "Open macOS Installer")
            } else {
                l.t("Перезапустить и обновить", "Restart and update")
            };
            if self.risk {
                ui.label(small(l.t("После перезапуска можно потерять вложения или несохранённые черновики в одном из аккаунтов.", "Restarting may discard attachments or unsaved drafts in one of your accounts.")));
                ui.checkbox(
                    &mut self.accepted,
                    l.t("Продолжить без сохранения", "Continue without saving"),
                );
            }
            if ui
                .add_enabled(!self.risk || self.accepted, primary(label))
                .clicked()
            {
                self.restart = true;
            }
        } else if ui.add(primary(l.t("Обновить", "Update"))).clicked() {
            self.start(v.into(), s, ui.ctx())
        }
    }
}
