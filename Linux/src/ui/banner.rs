//! Send previews over the session bus only. Text never appears in process arguments.
use eframe::egui::Context;
use futures_util::StreamExt;
use std::{collections::HashMap, sync::mpsc::Sender, time::Duration};
use tokio::sync::oneshot;
use zbus::{Connection, Proxy, zvariant::Value};
pub enum Event {
    Accepted(bool),
    Action(u64, bool),
    Finished(u64),
}
pub struct Banner {
    pub title: &'static str,
    pub body: String,
    pub locked_body: String,
    pub locked: u8,
    pub sound: usize,
    pub token: u64,
    pub interactive: bool,
    pub read_label: &'static str,
}
async fn unlocked(bus: &Connection) -> bool {
    for name in ["org.freedesktop.ScreenSaver", "org.gnome.ScreenSaver"] {
        let path = if name.starts_with("org.gnome") {
            "/org/gnome/ScreenSaver"
        } else {
            "/org/freedesktop/ScreenSaver"
        };
        if let Ok(proxy) = Proxy::new(bus, name, path, name).await
            && let Ok(active) = proxy.call::<_, _, bool>("GetActive", &()).await
        {
            return !active;
        }
    }
    false
}
impl Banner {
    pub async fn send(self, ctx: Context, tx: Sender<Event>, cancel: oneshot::Receiver<()>) {
        // Queue completion on the same channel as the click. Polling the
        // receiver lifetime in the UI can retire a click between frames.
        let token = self.token;
        self.run(ctx.clone(), tx.clone(), cancel).await;
        let _ = tx.send(Event::Finished(token));
        ctx.request_repaint();
    }

    async fn run(self, ctx: Context, tx: Sender<Event>, mut cancel: oneshot::Receiver<()>) {
        if cancel.try_recv() != Err(oneshot::error::TryRecvError::Empty) {
            return;
        }
        // Even when a read arrives mid-Notify, wait for the notification ID
        // before closing it. Closing by well-known name could hit a new daemon.
        let result = tokio::time::timeout(Duration::from_secs(5), self.notify()).await;
        let _ = tx.send(Event::Accepted(matches!(result, Ok(Ok(_)))));
        ctx.request_repaint();
        let Ok(Ok((bus, mut actions, owner, id, unlocked))) = result else {
            return;
        };
        let watch = async {
            while let Some(m) = actions.next().await {
                let header = m.header();
                if header.sender().is_none_or(|name| name.as_str() != owner) {
                    continue;
                }
                let Some(member) = header.member() else {
                    continue;
                };
                if member.as_str() == "NotificationClosed"
                    && m.body()
                        .deserialize::<(u32, u32)>()
                        .is_ok_and(|(key, _)| key == id)
                {
                    return false;
                }
                if member.as_str() == "ActionInvoked"
                    && self.interactive
                    && let Ok((key, action)) = m.body().deserialize::<(u32, String)>()
                    && key == id
                    && (action == "default" || unlocked && action == "read")
                {
                    let _ = tx.send(Event::Action(self.token, action == "read"));
                    ctx.request_repaint();
                    return true;
                }
            }
            false
        };
        let close = tokio::select! {
            biased;
            _ = &mut cancel => true,
            done = watch => done,
            _ = tokio::time::sleep(Duration::from_secs(24 * 3600)) => true,
        };
        if close {
            let _ = tokio::time::timeout(
                Duration::from_secs(3),
                bus.call_method(
                    Some(owner.as_str()),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "CloseNotification",
                    &(id,),
                ),
            )
            .await;
        }
    }

    async fn notify(
        &self,
    ) -> zbus::Result<(
        Connection,
        zbus::proxy::SignalStream<'static>,
        String,
        u32,
        bool,
    )> {
        let bus = Connection::session().await?;
        let unlocked = unlocked(&bus).await;
        if !unlocked && self.locked == 3 {
            return Err(zbus::Error::Failure("private".into()));
        }
        let text = if unlocked {
            &self.body
        } else {
            &self.locked_body
        };
        let text = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let proxy = Proxy::new(
            &bus,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await?;
        let signals = proxy.receive_all_signals().await?;
        let mut hints = HashMap::from([
            ("desktop-entry", Value::from("matterflow")),
            ("suppress-sound", Value::from(self.sound >= 2)),
        ]);
        if self.sound < 2 {
            hints.insert(
                "sound-name",
                Value::from(if self.sound == 1 {
                    "bell"
                } else {
                    "message-new-instant"
                }),
            );
        }
        let actions: Vec<&str> = if self.interactive && unlocked {
            vec!["default", "MatterFlow", "read", self.read_label]
        } else if self.interactive {
            vec!["default", "MatterFlow"]
        } else {
            vec![]
        };
        let response = proxy
            .call_method(
                "Notify",
                &(
                    "MatterFlow",
                    0u32,
                    "matterflow",
                    self.title,
                    text,
                    actions,
                    hints,
                    8000i32,
                ),
            )
            .await?;
        let owner = response
            .header()
            .sender()
            .ok_or_else(|| zbus::Error::Failure("missing notification owner".into()))?
            .to_string();
        let id = response.body().deserialize::<u32>()?;
        Ok((bus, signals, owner, id, unlocked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn cancelled_before_start_only_retires_its_own_token() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (cancel, receiver) = oneshot::channel();
        drop(cancel);
        let banner = Banner {
            title: "Test",
            body: String::new(),
            locked_body: String::new(),
            sound: 2,
            locked: 3,
            token: 19,
            interactive: true,
            read_label: "Read",
        };
        banner.send(Context::default(), tx, receiver).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Finished(19))));
        assert!(rx.try_recv().is_err());
    }

    struct Screen;
    #[zbus::interface(name = "org.freedesktop.ScreenSaver")]
    impl Screen {
        fn get_active(&self) -> bool {
            false
        }
    }

    struct Server {
        received: Arc<Notify>,
        release: Arc<Notify>,
        closed: tokio::sync::mpsc::UnboundedSender<u32>,
    }
    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Server {
        async fn notify(
            &self,
            _app: String,
            _previous: u32,
            _icon: String,
            _title: String,
            text: String,
            actions: Vec<String>,
            _hints: HashMap<String, zbus::zvariant::OwnedValue>,
            _timeout: i32,
        ) -> u32 {
            assert_eq!(text, "a &lt; b &amp; c");
            assert_eq!(actions, ["default", "MatterFlow", "read", "Прочитано"]);
            self.received.notify_one();
            self.release.notified().await;
            42
        }
        fn close_notification(&self, id: u32) {
            self.closed.send(id).unwrap();
        }
    }

    #[tokio::test]
    #[ignore = "MF_PRIVATE_BUS=1 dbus-run-session on a dedicated test bus only"]
    async fn remote_read_during_notify_and_mark_read_action() {
        assert_eq!(std::env::var("MF_PRIVATE_BUS").as_deref(), Ok("1"));
        let received = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let (closed, mut closes) = tokio::sync::mpsc::unbounded_channel();
        let name = "org.freedesktop.Notifications";
        let path = "/org/freedesktop/Notifications";
        let server = zbus::connection::Builder::session()
            .unwrap()
            .name(name)
            .unwrap()
            .name("org.freedesktop.ScreenSaver")
            .unwrap()
            .serve_at("/org/freedesktop/ScreenSaver", Screen)
            .unwrap()
            .serve_at(
                path,
                Server {
                    received: received.clone(),
                    release: release.clone(),
                    closed,
                },
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(8), async {
            for action in ["cancel", "read", "default"] {
                let (tx, rx) = std::sync::mpsc::channel();
                let (cancel, receiver) = oneshot::channel();
                let banner = Banner { title: "Test", body: "a < b & c".into(), locked_body: "hidden".into(),
                    sound: 2, locked: 3, token: 51, interactive: true, read_label: "Прочитано" };
                let task = tokio::spawn(banner.send(Context::default(), tx, receiver));
                received.notified().await;
                if action == "cancel" { drop(cancel); }
                release.notify_one();
                if action != "cancel" {
                    for id in [43u32, 42] {
                        server.emit_signal(None::<&str>, path, name, "ActionInvoked", &(id, action)).await.unwrap();
                    }
                }
                assert_eq!(closes.recv().await, Some(42));
                task.await.unwrap();
                assert!(matches!(rx.try_recv(), Ok(Event::Accepted(true))));
                if action != "cancel" {
                    assert!(matches!(rx.try_recv(), Ok(Event::Action(51, read)) if read == (action == "read")));
                }
                assert!(matches!(rx.try_recv(), Ok(Event::Finished(51))));
                assert!(rx.try_recv().is_err());
            }
        }).await.unwrap();
    }
}
