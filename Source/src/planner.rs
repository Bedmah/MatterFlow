//! Server-owned drafts, scheduled posts and previews for followed threads.
use super::*;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Chat,
    Discussion,
    Drafts,
    Scheduled,
}
type Restore = (String, Option<String>, Option<(String, f32)>);
#[derive(Default)]
pub struct Desk {
    pub page: Shelf,
    pub filter: String,
    pub drafts: Vec<WorkingPost>,
    pub planned: Vec<WorkingPost>,
    pub dialog: Option<Plan>,
    pub previews: HashMap<String, Option<Post>>,
    pub last_channels: Vec<String>,
    pub anchors: HashMap<String, (String, f32)>,
    pub preview: bool,
    pub note: Option<String>,
    pub people_cursor: usize,
    pub search_at: Option<Instant>,
    pub reload: Option<Instant>,
    pub restore: Option<Restore>,
    pub emoji_term: String,
    pub emoji_at: Option<Instant>,
    pub more_emoji: Vec<Emoji>,
    pub failed: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Save,
    Cancel,
    Now,
}
pub struct Plan {
    pub zone: jiff::tz::TimeZone,
    pub post: WorkingPost,
    pub scheduled: bool,
    pub action: Operation,
    pub date: String,
    pub time: String,
    pub from_composer: bool,
    pub original: String,
    pub quote: Option<String>,
    pub picker: u8,
    pub reveal: bool,
}
pub fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}
pub fn reminder_zone(user: &User) -> jiff::tz::TimeZone {
    let key = if matches!(
        user.timezone["useAutomaticTimezone"].as_str(),
        Some("false")
    ) || user.timezone["useAutomaticTimezone"] == false
    {
        "manualTimezone"
    } else {
        "automaticTimezone"
    };
    user.timezone[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .and_then(|v| jiff::tz::TimeZone::get(v).ok())
        .unwrap_or_else(jiff::tz::TimeZone::system)
}
pub fn in_zone(ms: i64, tz: &jiff::tz::TimeZone) -> jiff::Zoned {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap_or_else(|_| jiff::Timestamp::now())
        .to_zoned(tz.clone())
}
pub fn tomorrow_at_nine(ms: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
    let tomorrow = in_zone(ms, tz).date().tomorrow().ok()?;
    parse_in(&tomorrow.strftime(DATE).to_string(), "09:00", tz)
}
pub fn local_time(ms: i64) -> jiff::Zoned {
    jiff::Timestamp::from_millisecond(ms)
        .unwrap_or_else(|_| jiff::Timestamp::now())
        .to_zoned(jiff::tz::TimeZone::system())
}
pub const DATE: &str = "%d.%m.%Y";
pub const TIME: &str = "%H:%M";
pub fn search_terms(input: &str) -> String {
    input
        .split_inclusive(char::is_whitespace)
        .map(|part| {
            let term = part.trim_end();
            if let Some((key, value)) = term.split_once(':')
                && matches!(key, "on" | "before" | "after")
                && let Ok(day) = jiff::civil::Date::strptime(DATE, value)
            {
                return format!("{key}:{day}{}", &part[term.len()..]);
            }
            part.to_string()
        })
        .collect()
}
pub fn parse(date: &str, time: &str) -> Option<i64> {
    parse_in(date, time, &jiff::tz::TimeZone::system())
}
pub fn parse_in(date: &str, time: &str, tz: &jiff::tz::TimeZone) -> Option<i64> {
    if date.trim().len() != 10 || time.trim().len() != 5 {
        return None;
    }
    let dt = jiff::civil::DateTime::strptime(
        "%d.%m.%Y %H:%M",
        format!("{} {}", date.trim(), time.trim()),
    )
    .ok()?;
    Some(
        tz.to_ambiguous_zoned(dt)
            .unambiguous()
            .ok()?
            .timestamp()
            .as_millisecond(),
    )
}
impl Plan {
    pub fn change(post: WorkingPost, scheduled: bool, action: Operation) -> Self {
        let when = local_time(if post.scheduled_at > 0 {
            post.scheduled_at
        } else {
            now() + 3600000
        });
        Self {
            zone: when.time_zone().clone(),
            original: post.message.clone(),
            quote: None,
            picker: 0,
            reveal: false,
            post,
            scheduled,
            action,
            date: when.strftime(DATE).to_string(),
            time: when.strftime(TIME).to_string(),
            from_composer: false,
        }
    }
}
impl Chat {
    pub fn enabled(&self, key: &str) -> bool {
        let v = &self.extra.cfg[key];
        v == true || v == "true"
    }
    pub fn plan(&mut self, scheduled: bool, root: String) {
        let ch = self.current.clone();
        let key = slot(&ch, &root);
        if !self.valid_slot(&key) {
            return;
        }
        let mut post = if scheduled {
            WorkingPost::default()
        } else {
            self.desk
                .drafts
                .iter()
                .find(|p| p.channel_id == ch && p.root_id == root)
                .cloned()
                .unwrap_or_default()
        };
        post.message = self.drafts.get(&key).to_string();
        post.channel_id = ch;
        post.root_id = root;
        let mut plan = Plan::change(post, scheduled, Operation::Save);
        plan.from_composer = true;
        plan.quote = self.drafts.1.get(&key).cloned();
        self.desk.dialog = Some(plan)
    }
}
pub(super) enum WorkReply {
    List(String, bool, Vec<WorkingPost>),
    Done(String, bool, bool, String, String, Vec<std::path::PathBuf>),
    ReadAll(String),
    Preview(String, String, Option<Box<Post>>),
    History(String, Vec<Post>, String, f32),
    Emoji(String, Vec<Emoji>),
}
impl Controller {
    pub fn shelf(&mut self, page: Shelf) {
        self.dismiss();
        self.chat.desk.filter.clear();
        self.chat.desk.page = page;
        self.chat.desk.note = None;
        if page == Shelf::Discussion {
            self.chat.panel = Panel::Tracked;
            self.tracked()
        } else {
            self.fetch_work(page == Shelf::Scheduled)
        }
    }
    pub fn fetch_work(&mut self, scheduled: bool) {
        if !self.chat.enabled(if scheduled {
            "ScheduledPosts"
        } else {
            "AllowSyncedDrafts"
        }) {
            return;
        }
        let team = self.chat.team.clone();
        if team.is_empty() {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.chat.desk.failed = false;
        self.run("worklist", async move {
            let rows = api.working_posts(&team, scheduled).await?;
            Ok(Reply::Work(WorkReply::List(team, scheduled, rows)))
        });
    }
    pub fn commit_work(&mut self) {
        if self.running("worksave") || self.running("send") {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let Some(d) = &self.chat.desk.dialog else {
            return;
        };
        let mut p = d.post.clone();
        if d.from_composer {
            let key = slot(&p.channel_id, &p.root_id);
            if !self.chat.valid_slot(&key)
                || p.message.trim().is_empty() && !self.chat.attached.contains_key(&key)
            {
                return;
            }
            match self
                .chat
                .outgoing(&api.base, d.quote.as_deref(), &p.message)
            {
                Ok(v) => p.message = v,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        p.fields.insert(
            "user_id".to_owned(),
            serde_json::Value::String(self.chat.me.id.clone()),
        );
        let scheduled = d.scheduled;
        let op = d.action;
        let compose = d.from_composer;
        let origin = d.original.clone();
        if scheduled && op != Operation::Cancel {
            if p.recurring() {
                return;
            }
            p.scheduled_at = if op == Operation::Now {
                now()
            } else {
                let Some(ms) = parse(&d.date, &d.time).filter(|v| *v > now() + 5000) else {
                    return;
                };
                ms
            };
            p.error_code.clear();
            p.processed_at = 0;
        }
        let files = if compose {
            self.chat
                .attached
                .get(&slot(&p.channel_id, &p.root_id))
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let paths = files.iter().map(|f| f.path.clone()).collect();
        let meter = self.progress.reset();
        let team = self.chat.team.clone();
        self.error = None;
        self.run("worksave", async move {
            if op == Operation::Cancel {
                api.remove_work(&p, scheduled).await?;
            } else {
                for f in files {
                    let progress = meter.clone();
                    let id = if let Some(id) = f.uploaded {
                        id
                    } else if let Some(b) = f.image {
                        api.upload(&p.channel_id, "Clipboard.png", (*b).clone())
                            .await?
                    } else {
                        api.upload_path(&p.channel_id, &f.path, move |n, m| progress.set(n, m))
                            .await?
                    };
                    p.file_ids.get_or_insert_default().push(id);
                }
                let stamp = now();
                p.update_at = stamp;
                if p.create_at == 0 {
                    p.create_at = stamp;
                }
                if p.fields.get("props").is_none() {
                    p.fields.insert("props".into(), serde_json::json!({}));
                }
                api.save_work(&p, scheduled).await?;
            }
            Ok(Reply::Work(WorkReply::Done(
                team,
                scheduled,
                compose,
                slot(&p.channel_id, &p.root_id),
                origin,
                paths,
            )))
        });
    }
    pub fn latest(&mut self, root: String) {
        if self.running("previewreply") || self.chat.desk.previews.contains_key(&root) {
            return;
        }
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        self.run("previewreply", async move {
            let p = a.latest_reply(&root).await.ok().flatten().map(Box::new);
            Ok(Reply::Work(WorkReply::Preview(team, root, p)))
        });
    }
    pub fn read_all(&mut self) {
        let Some(a) = self.api.clone() else { return };
        let team = self.chat.team.clone();
        self.run("readall", async move {
            a.read_all_threads(&team).await?;
            Ok(Reply::Work(WorkReply::ReadAll(team)))
        });
    }
    pub fn restore_context(&mut self) {
        let Some((ch, thread, anchor)) = self.chat.desk.restore.take() else {
            return;
        };
        if ch != self.chat.current || self.chat.active().is_none() {
            return;
        }
        if let Some(root) = thread {
            self.thread(root);
        }
        if let Some((id, y)) = anchor
            && let Some(a) = self.api.clone()
        {
            self.run("restorepoint", async move {
                let (channel, posts) = a.around(&id).await?;
                Ok(Reply::Work(WorkReply::History(channel, posts, id, y)))
            });
        }
    }
    fn desk_tick(&mut self) {
        let d = &mut self.chat.desk;
        if d.reload.is_some_and(|v| v <= Instant::now()) {
            d.reload = None;
            if matches!(d.page, Shelf::Scheduled | Shelf::Drafts) {
                let scheduled = d.page == Shelf::Scheduled;
                self.fetch_work(scheduled)
            }
        }
        if self
            .chat
            .desk
            .search_at
            .is_some_and(|v| v <= Instant::now())
        {
            self.chat.desk.search_at = None;
            if matches!(
                self.chat.panel,
                Panel::People | Panel::Search | Panel::Directory | Panel::Files
            ) {
                self.search()
            }
        }
        if self.chat.desk.emoji_at.is_some_and(|v| v <= Instant::now()) {
            self.chat.desk.emoji_at = None;
            let q = self.chat.desk.emoji_term.clone();
            if !q.is_empty()
                && self.chat.extra.picker.is_some()
                && let Some(a) = self.api.clone()
            {
                self.run("findemoji", async move {
                    let list = a.find_emoji(&q).await?;
                    Ok(Reply::Work(WorkReply::Emoji(q, list)))
                });
            }
        }
        for time in [
            self.chat.desk.search_at,
            self.chat.desk.reload,
            self.chat.desk.emoji_at,
        ]
        .into_iter()
        .flatten()
        {
            self.ctx
                .request_repaint_after(time.saturating_duration_since(Instant::now()))
        }
    }
    pub(super) fn work_tick(&mut self) {
        self.desk_tick()
    }
    pub(super) fn completed_work(&mut self, w: WorkReply) {
        let c = &mut self.chat;
        match w {
            WorkReply::List(team, scheduled, rows) if team == c.team => {
                if scheduled {
                    c.desk.planned = rows
                } else {
                    c.desk.drafts = rows
                }
            }
            WorkReply::Done(team, scheduled, compose, ch, origin, paths) => {
                c.desk.dialog = None;
                if compose
                    && c.drafts.get(&ch) == origin
                    && c.attached
                        .get(&ch)
                        .into_iter()
                        .flatten()
                        .map(|f| &f.path)
                        .eq(paths.iter())
                {
                    c.drafts.clear(&ch);
                    c.attached.remove(&ch);
                }
                if c.team == team {
                    self.shelf(if scheduled {
                        Shelf::Scheduled
                    } else {
                        Shelf::Drafts
                    });
                    self.chat.desk.note = Some(
                        if scheduled {
                            "Расписание обновлено"
                        } else {
                            "Черновики обновлены"
                        }
                        .into(),
                    );
                }
            }
            WorkReply::ReadAll(team) if team == c.team => self.tracked(),
            WorkReply::Preview(team, id, p) if team == c.team => {
                if c.desk.previews.len() >= 256 {
                    c.desk.previews.clear()
                }
                c.desk.previews.insert(id, p.map(|v| *v));
            }
            WorkReply::History(ch, posts, id, delta) if ch == c.current => {
                c.anchor = Some((id, delta));
                c.just_opened = false;
                c.go_end = false;
                c.feed.page(posts);
                c.more = true;
                self.profiles()
            }
            WorkReply::Emoji(term, mut list) if term == c.desk.emoji_term => {
                list.truncate(200);
                c.desk.more_emoji = list;
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_roundtrip() {
        assert_eq!(
            search_terms("on:18.02.2027  after:10.01.2026 test"),
            "on:2027-02-18  after:2026-01-10 test"
        );
        assert!(parse("18.02.2027", "24:12").is_none());
        assert!(parse("29.02.2025", "22:00").is_none());
        let value = parse("18.02.2027", "08:24").unwrap();
        assert_eq!(
            local_time(value).strftime("%d.%m.%Y %H:%M").to_string(),
            "18.02.2027 08:24"
        );
    }
}
