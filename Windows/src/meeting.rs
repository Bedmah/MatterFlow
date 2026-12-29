use super::{Controller, Panel, Reply, actions::Update};
use matterflow::api::{Error, ktalk};
use std::time::{Duration, Instant};
use url::Url;

pub enum Stage {
    Confirm,
    Pending,
    Created(Option<Url>),
    Failed(Error),
}
pub struct Meeting {
    pub channel: String,
    pub root: String,
    pub sound: bool,
    pub stage: Stage,
    pub candidate: Option<Url>,
    pub started: Instant,
    pub session: u64,
    pub side: Option<u64>,
}

impl Controller {
    pub fn meeting_target(&self, thread: bool) -> Option<(&str, &str)> {
        self.meeting_lane(thread, false)
    }
    pub fn meeting_lane(&self, thread: bool, side: bool) -> Option<(&str, &str)> {
        let c = &self.chat;
        if self.api.is_none()
            || self.paused
            || !c.extra.plugins.iter().any(|id| id == ktalk::PLUGIN)
        {
            return None;
        }
        let (channel, root) = if side {
            if thread || !c.pinned(&c.split.id) || c.split.closing {
                return None;
            }
            (c.split.id.as_str(), "")
        } else if thread {
            let Panel::Thread(id) = &c.panel else {
                return None;
            };
            let post = c
                .results
                .iter()
                .find(|p| p.id == *id && p.delete_at == 0 && p.root_id.is_empty())?;
            (post.channel_id.as_str(), post.id.as_str())
        } else {
            (c.current.as_str(), "")
        };
        if !c.members.contains_key(channel)
            || !c
                .channels
                .iter()
                .any(|ch| ch.id == channel && ch.delete_at == 0)
        {
            return None;
        }
        Some((channel, root))
    }

    pub fn ask_meeting(&mut self, thread: bool) {
        self.ask_meeting_lane(thread, false)
    }
    pub fn ask_meeting_lane(&mut self, thread: bool, side: bool) {
        if self.running("ktalk") || self.chat.extra.meeting.is_some() {
            return;
        }
        let Some((channel, root)) = self.meeting_lane(thread, side) else {
            return;
        };
        self.chat.extra.meeting = Some(Meeting {
            channel: channel.into(),
            root: root.into(),
            sound: false,
            stage: Stage::Confirm,
            candidate: None,
            started: Instant::now(),
            session: self.serial_session,
            side: side.then_some(self.chat.split.token),
        });
    }
    pub fn meeting_valid(&self, m: &Meeting) -> bool {
        m.session == self.serial_session
            && m.side.is_none_or(|v| v == self.chat.split.token)
            && self.meeting_lane(!m.root.is_empty(), m.side.is_some())
                == Some((&m.channel, &m.root))
    }
    pub fn start_meeting(&mut self) {
        let Some(m) = &self.chat.extra.meeting else {
            return;
        };
        if !self.meeting_valid(m) || !matches!(m.stage, Stage::Confirm) || self.running("ktalk") {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let m = self.chat.extra.meeting.as_mut().unwrap();
        m.stage = Stage::Pending;
        m.started = Instant::now();
        let (channel, root, sound, session) =
            (m.channel.clone(), m.root.clone(), m.sound, m.session);
        self.run("ktalk", async move {
            let result = api.ktalk_create(&channel, &root, sound).await;
            Ok(Reply::Extra(Update::Meeting(session, result)))
        });
    }
    pub(crate) fn meeting_event(&mut self, channel: String, root: String, raw: String) {
        let Some(m) = self.chat.extra.meeting.as_mut() else {
            return;
        };
        if m.session != self.serial_session
            || m.started.elapsed() > Duration::from_secs(25)
            || !matches!(m.stage, Stage::Pending | Stage::Created(None))
            || (!channel.is_empty() && channel != m.channel)
            || (!root.is_empty() && root != m.root)
        {
            return;
        }
        // WebSocket broadcasts may have no correlation ID and may come from
        // another device. Only offer a manual link after a successful POST.
        if m.candidate.is_none() {
            m.candidate = ktalk::link(&raw);
        }
    }
}
