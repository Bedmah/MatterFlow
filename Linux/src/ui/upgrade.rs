use super::*;
use matterflow::updates::{check, parse};
pub(crate) struct Manager {
    enabled: bool,
    job: Option<tokio::sync::oneshot::Receiver<Option<String>>>,
    result: Option<Option<String>>,
}
impl Manager {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            job: None,
            result: None,
        }
    }
    pub fn tick(&mut self, _: &Context, _: &mut Controller, _: &mut services::Services) {
        if let Some(rx) = &mut self.job {
            match rx.try_recv() {
                Ok(v) => {
                    self.result = Some(v);
                    self.job = None
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.job = None;
                    self.result = Some(None)
                }
                _ => {}
            }
        }
    }
    pub fn invalidate_policy(&mut self) {
        if !matterflow::policy::Policy::read().updates {
            self.job = None;
            self.result = None
        }
    }
    pub fn available(&self) -> Option<&str> {
        self.result
            .as_ref()?
            .as_deref()
            .filter(|s| parse(s) > parse(env!("CARGO_PKG_VERSION")))
    }
    pub fn header(&mut self, ui: &mut Ui, l: Lang, _: &Controller, _: bool) {
        if let Some(v) = self.available() {
            ui.hyperlink_to(
                format!("Linux {v}"),
                format!("https://github.com/Bedmah/MatterFlow/releases/tag/linux-v{v}"),
            )
            .on_hover_text(l.t("Открыть выпуск", "View release"));
        }
    }
    pub fn controls(&mut self, ui: &mut Ui, l: Lang, s: &Controller) {
        ui.label(concat!("MatterFlow Linux ", env!("CARGO_PKG_VERSION")));
        ui.label(l.t("Установка и обновление выполняются в терминале. Скачайте новый пакет и выполните команду в папке загрузки.","Download the new package and run the command in its directory."));
        let v = self.available().unwrap_or(env!("CARGO_PKG_VERSION"));
        let command = if std::path::Path::new("/etc/fedora-release").exists() {
            format!("sudo dnf install ./matterflow-{v}-1.x86_64.rpm")
        } else {
            format!("sudo apt install ./matterflow_{v}_amd64.deb")
        };
        ui.code(&command);
        if ui
            .button(l.t("Копировать команду", "Copy command"))
            .clicked()
        {
            ui.ctx().copy_text(command)
        }
        if !self.enabled || !matterflow::policy::Policy::read().updates {
            return;
        }
        if self.job.is_some() {
            ui.spinner();
            return;
        }
        if ui
            .button(l.t("Проверить обновления Linux", "Check for Linux updates"))
            .clicked()
        {
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.job = Some(rx);
            let ctx = ui.ctx().clone();
            s.rt.spawn(async move {
                let _ = tx.send(check().await);
                ctx.request_repaint();
            });
        }
        if let Some(v) = &self.result {
            if self.available().is_some() {
                self.header(ui, l, s, false)
            } else if v.is_some() {
                ui.label(l.t("Обновлений нет", "Up to date"));
            } else {
                ui.label(l.t(
                    "Не удалось получить версию Linux",
                    "Linux version unavailable",
                ));
            }
        }
    }
}
