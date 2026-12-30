use eframe::egui::Context;
use ksni::TrayMethods;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
struct Tray {
    tx: mpsc::Sender<u8>,
    ctx: Context,
    en: bool,
    online: Arc<AtomicBool>,
}
impl Tray {
    fn send(&self, n: u8) {
        let _ = self.tx.send(n);
        self.ctx.request_repaint();
    }
}
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "matterflow".into()
    }
    fn title(&self) -> String {
        "MatterFlow".into()
    }
    fn icon_name(&self) -> String {
        "matterflow".into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.send(0)
    }
    fn watcher_online(&self) {
        self.online.store(true, Ordering::Release)
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.online.store(false, Ordering::Release);
        self.ctx.request_repaint();
        true
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let labels = if self.en {
            ["Open", "Settings", "Quit"]
        } else {
            ["Открыть", "Настройки", "Выход"]
        };
        labels
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                ksni::menu::StandardItem {
                    label: name.into(),
                    activate: Box::new(move |t: &mut Tray| t.send(i as u8)),
                    ..Default::default()
                }
                .into()
            })
            .collect()
    }
}
pub struct Control {
    online: Arc<AtomicBool>,
    rx: mpsc::Receiver<u8>,
    _task: tokio::task::JoinHandle<()>,
}
impl Control {
    pub fn poll(&self) -> Option<u8> {
        self.rx.try_recv().ok()
    }
    pub fn online(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        self._task.abort()
    }
}
pub fn start(ctx: Context, rt: &tokio::runtime::Runtime, en: bool) -> Control {
    let (tx, rx) = mpsc::channel();
    let online = Arc::new(AtomicBool::new(false));
    let tray = Tray {
        tx,
        ctx,
        en,
        online: online.clone(),
    };
    let flag = online.clone();
    let task = rt.spawn(async move {
        if let Ok(_handle) = tray.spawn().await {
            flag.store(true, Ordering::Release);
            std::future::pending::<()>().await
        }
    });
    Control {
        rx,
        online,
        _task: task,
    }
}
