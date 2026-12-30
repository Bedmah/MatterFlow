//! Send previews over the session bus only. Text never appears in process arguments.
use super::services::Page;
use eframe::egui::Context;
use futures_util::StreamExt;
use std::{collections::HashMap, sync::mpsc::Sender, time::Duration};
use zbus::{Connection, Proxy, zvariant::Value};
pub enum Event {
    Accepted(bool),
    Jump(Page, u64, String),
}
pub struct Banner {
    pub title: &'static str,
    pub body: String,
    pub locked_body: String,
    pub locked: u8,
    pub sound: usize,
    pub jump: Option<(Page, u64, String)>,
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
    pub async fn send(self, ctx: Context, tx: Sender<Event>) {
        let result = tokio::time::timeout(Duration::from_secs(5), self.notify()).await;
        let ok = matches!(result, Ok(Ok(_)));
        let _ = tx.send(Event::Accepted(ok));
        ctx.request_repaint();
        if let Ok(Ok((mut actions, id))) = result
            && let Some((page, session, post)) = self.jump
        {
            let _ = tokio::time::timeout(Duration::from_secs(24 * 3600), async {
                while let Some(m) = actions.next().await {
                    let header = m.header();
                    let Some(member) = header.member() else {
                        continue;
                    };
                    if member.as_str() == "NotificationClosed"
                        && m.body()
                            .deserialize::<(u32, u32)>()
                            .is_ok_and(|(key, _)| key == id)
                    {
                        break;
                    }
                    if member.as_str() == "ActionInvoked"
                        && let Ok((key, action)) = m.body().deserialize::<(u32, String)>()
                        && key == id
                        && action == "default"
                    {
                        let _ = tx.send(Event::Jump(page, session, post));
                        ctx.request_repaint();
                        break;
                    }
                }
            })
            .await;
        }
    }
    async fn notify(&self) -> zbus::Result<(zbus::proxy::SignalStream<'static>, u32)> {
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
        let actions: Vec<&str> = if self.jump.is_some() {
            vec!["default", "MatterFlow"]
        } else {
            vec![]
        };
        let id: u32 = proxy
            .call(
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
        Ok((signals, id))
    }
}
