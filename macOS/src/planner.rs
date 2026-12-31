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
    pub queue_view: Option<(String, String)>,
    pub schedule_issue: Option<Error>,
    pub schedule_at: Option<Instant>,
    pub loaded: bool,
    last_due: i64,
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
    token: u64,
    pub(super) permit: std::sync::Arc<()>,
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
    pub move_only: bool,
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
            token: rand::random(),
            permit: Default::default(),
            zone: when.time_zone().clone(),
            original: post.message.clone(),
            quote: None,
            picker: 0,
            reveal: false,
            move_only: false,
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
    pub fn plan(&mut self, scheduled: bool, root: String,ch:String) {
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
pub(super) struct DraftRevision {
    key: String,
    text: String,
    quote: Option<String>,
    attachments: Vec<u64>,
}
impl DraftRevision {
    fn unchanged(&self, chat: &Chat) -> bool {
        chat.drafts.get(&self.key) == self.text
            && chat.drafts.1.get(&self.key) == self.quote.as_ref()
            && chat
                .attached
                .get(&self.key)
                .into_iter()
                .flatten()
                .map(|file| file.id)
                .eq(self.attachments.iter().copied())
    }
}
pub(super) enum WorkReply {
    List(String, bool, Vec<WorkingPost>),
    Done(String, bool, u64, Option<DraftRevision>),
    Unconfirmed(String, bool),
    ReadAll(String),
    Preview(String, String, Option<Box<Post>>),
    History(String, WindowPage, String, f32),
    Emoji(String, Vec<Emoji>),
}
impl Desk {
    pub fn queue<'a>(
        &'a self,
        channel: &'a str,
        root: &'a str,
    ) -> impl Iterator<Item = &'a WorkingPost> {
        self.planned
            .iter()
            .filter(move |p| p.channel_id == channel && (root.is_empty() || p.root_id == root))
    }
    pub fn observe_schedule(&mut self, delay: u64) {
        let at = Instant::now() + Duration::from_millis(delay);
        self.schedule_at = Some(self.schedule_at.map_or(at, |v| v.min(at)));
    }
    pub fn reset_queue(&mut self) {
        self.planned.clear();
        self.queue_view = None;
        self.schedule_issue = None;
        self.schedule_at = None;
        self.loaded = false;
        self.last_due = 0;
    }
}
fn own_rows(rows: &mut Vec<WorkingPost>, user: &str) {
    let mut seen = HashSet::new();
    rows.retain(|p| {
        p.fields.get("user_id").and_then(|v| v.as_str()) == Some(user)
            && (p.processed_at == 0 || !p.error_code.is_empty())
            && seen.insert(p.id.clone())
    });
    rows.sort_by_key(|p| p.scheduled_at);
}
fn same_job(a: &WorkingPost, b: &WorkingPost) -> bool {
    a.channel_id == b.channel_id
        && a.root_id == b.root_id
        && a.message == b.message
        && a.scheduled_at == b.scheduled_at
        && a.file_ids.as_deref().unwrap_or_default() == b.file_ids.as_deref().unwrap_or_default()
        && ["repeat_type", "repeat_timezone"]
            .iter()
            .all(|k| a.fields.get(*k) == b.fields.get(*k))
}
impl Controller {
    pub fn show_queue(&mut self, root: &str,ch:String) {
        self.chat.desk.queue_view = Some((ch, root.to_owned()));
        self.fetch_work(true);
    }
    fn queue_tick(&mut self) {
        if self.api.is_none() || self.chat.team.is_empty() || !self.chat.enabled("ScheduledPosts") {
            return;
        }
        let busy = self.running("schedule-list") || self.running("worksave");
        let d = &mut self.chat.desk;
        if !d.loaded && d.schedule_issue.is_none() && d.schedule_at.is_none() && !busy {
            d.observe_schedule(100)
        }
        if let Some(time) = d.schedule_at {
            if time > Instant::now() {
                self.ctx
                    .request_repaint_after(time.saturating_duration_since(Instant::now()))
            } else if !busy {
                self.fetch_work(true)
            }
        }
    }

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
        if scheduled {
            if self.running("worksave") {
                self.chat.desk.observe_schedule(400);
                return;
            }
            self.chat.desk.schedule_at = None;
            if self.running("schedule-list") {
                self.chat.desk.observe_schedule(700);
                return;
            }
            self.run("schedule-list", async move {
                let rows = api.working_posts(&team, true).await?;
                Ok(Reply::Work(WorkReply::List(team, true, rows)))
            });
            return;
        }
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
        let token = d.token;
        // run() moves the permit into the controller for this one attempt.
        let api = api.scoped_to(&d.permit);
        if scheduled && op != Operation::Cancel {
            if p.recurring() && op == Operation::Now {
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
        if !scheduled && !files.is_empty() {
            self.error = Some(Error::LocalFile);
            return;
        }
        let revision = compose.then(|| {
            let key = slot(&p.channel_id, &p.root_id);
            DraftRevision {
                quote: self.chat.drafts.1.get(&key).cloned(),
                key,
                text: d.original.clone(),
                attachments: files.iter().map(|f| f.id).collect(),
            }
        });
        let meter = self.progress.reset();
        let team = self.chat.team.clone();
        self.error = None;
        {
            let me = self.chat.me.id.clone();
            if scheduled
                && !p.id.is_empty()
                && !self.chat.desk.planned.iter().any(|j| {
                    j.id == p.id
                        && j.channel_id == p.channel_id
                        && j.root_id == p.root_id
                        && j.update_at == p.update_at
                })
            {
                self.error = Some(Error::Missing);
                return;
            }
            let ids = self
                .chat
                .desk
                .planned
                .iter()
                .map(|j| j.id.clone())
                .collect::<HashSet<_>>();
            if scheduled {
                self.cancel("schedule-list");
            }
            self.run("worksave", async move {
                let result: Result<()> = async {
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
                                api.upload_selected(
                                    &p.channel_id,
                                    &f.path,
                                    f.selected.as_ref(),
                                    move |n, m| progress.set(n, m),
                                )
                                .await?
                            };
                            p.file_ids.get_or_insert_default().push(id);
                        }
                        if op == Operation::Now {
                            p.scheduled_at = now();
                        }
                        p.update_at = now();
                        if p.create_at == 0 {
                            p.create_at = p.update_at
                        }
                        p.fields.entry("props").or_insert(serde_json::json!({}));
                        api.save_work(&p, scheduled).await?;
                    }
                    Ok(())
                }
                .await;
                if let Err(e) = result {
                    // A malformed success response cannot authorize removal
                    // of local data. Refresh the list without repeating POST.
                    if e == Error::Protocol {
                        return Ok(Reply::Work(WorkReply::Unconfirmed(team, scheduled)));
                    }
                    if !scheduled || !e.uncertain() {
                        return Err(e);
                    }
                    let mut rows = api.working_posts(&team, true).await.map_err(|_| e)?;
                    own_rows(&mut rows, &me);
                    // A vanished row is not proof of delivery. Never recreate or resend it.
                    let confirmed = match op {
                        Operation::Now => false,
                        Operation::Cancel => !rows.iter().any(|j| j.id == p.id),
                        Operation::Save => {
                            rows.iter()
                                .filter(|j| {
                                    if p.id.is_empty() {
                                        !ids.contains(&j.id) && same_job(j, &p)
                                    } else {
                                        j.id == p.id && same_job(j, &p)
                                    }
                                })
                                .count()
                                == 1
                        }
                    };
                    if !confirmed {
                        return Err(e);
                    }
                }
                Ok(Reply::Work(WorkReply::Done(
                    team, scheduled, token, revision,
                )))
            });
        }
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
            let flat = self.chat.inline(&ch);
            self.run("restorepoint", async move {
                let (channel, posts) = a.around_mode(&id, flat).await?;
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
        self.queue_tick();
        self.desk_tick()
    }
    pub(super) fn completed_work(&mut self, w: WorkReply) {
        let c = &mut self.chat;
        match w {
            WorkReply::List(team, scheduled, mut rows) if team == c.team => {
                if scheduled {
                    own_rows(&mut rows, &c.me.id);
                    c.desk.schedule_issue = None;
                    c.desk.loaded = true;
                    if let Some(at) = rows
                        .iter()
                        .filter(|v| v.error_code.is_empty())
                        .map(|v| v.scheduled_at)
                        .find(|at| *at > now() || *at > c.desk.last_due)
                    {
                        let wait = at.saturating_sub(now()).max(0) as u64;
                        if wait == 0 {
                            c.desk.last_due = at
                        }
                        c.desk.observe_schedule(
                            wait.min(86400000) + if wait == 0 { 15000 } else { 2200 },
                        );
                    }
                    c.desk.planned = rows;
                    self.ctx.request_repaint();
                } else {
                    // A list started before user_removed may still include a
                    // channel that has since been evicted. Scheduled posts are
                    // different: the API may still return the user's own jobs.
                    let active: HashSet<_> = c.channels.iter().map(|ch| &ch.id).collect();
                    rows.retain(|p| {
                        active.contains(&p.channel_id)
                            && p.fields
                                .get("user_id")
                                .is_none_or(|v| v.as_str() == Some(&c.me.id))
                    });
                    c.desk.drafts = rows
                }
            }
            WorkReply::Unconfirmed(team, scheduled) if team == c.team => {
                self.error = Some(Error::Protocol);
                self.fetch_work(scheduled);
            }
            WorkReply::Done(team, scheduled, token, revision) => {
                if c.team != team {
                    return;
                }
                if c.desk.dialog.as_ref().is_some_and(|d| d.token == token) {
                    c.desk.dialog = None;
                }
                if let Some(revision) = revision
                    && revision.unchanged(c)
                {
                    c.drafts.clear(&revision.key);
                    c.attached.remove(&revision.key);
                    c.checkpoint.next = None;
                }
                if c.team == team {
                    if scheduled {
                        self.fetch_work(true)
                    } else {
                        self.shelf(Shelf::Drafts)
                    }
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
                if let Some(v)=&p{c.track_signal(v);}
 if !c.removals.contains(&id){c.desk.previews.insert(id, p.filter(|p|p.delete_at==0&&!c.removals.contains(&p.id)).map(|v| *v));}
            }
            WorkReply::History(ch, posts, id, delta) if ch == c.current => {
                c.anchor = Some((id, delta));
                c.just_opened = false;
                c.go_end = false;
                c.install_window(posts);
                self.receipts.progress.wake(false);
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
    fn delayed_save_targets_the_submitted_revision_only() {
        let mut s = Controller::new(Default::default(), false);
        let c = &mut s.chat;
        c.team = "team".into();
        *c.drafts.text("room") = "caption".into();
        let file = |id| Attachment {
            id,
            path: "same.txt".into(),
            selected: None,
            _lease: None,
            image: None,
            uploaded: None,
        };
        c.attached.insert("room".into(), vec![file(1)]);
        let revision = || DraftRevision {
            key: "room".into(),
            text: "caption".into(),
            quote: None,
            attachments: vec![1],
        };
        let success = || WorkReply::Done("team".into(), true, 0, Some(revision()));
        c.attached.insert("room".into(), vec![file(2)]);
        s.completed_work(success());
        assert_eq!(s.chat.attached["room"][0].id, 2);
        s.chat.attached.insert("room".into(), vec![file(1)]);
        s.chat.drafts.1.insert("room".into(), "quote".into());
        s.completed_work(success());
        assert_eq!(s.chat.drafts.1["room"], "quote");
        s.chat.drafts.1.clear();
        s.completed_work(success());
        assert!(!s.chat.drafts.has("room") && !s.chat.attached.contains_key("room"));
    }

    #[test]
    fn planner_cancel_does_not_depend_on_the_window() {
        let mut s = Controller::new(Default::default(), false);
        let plan = Plan::change(
            WorkingPost {
                channel_id: "room".into(),
                ..Default::default()
            },
            true,
            Operation::Save,
        );
        let observer = std::sync::Arc::downgrade(&plan.permit);
        s.chat.desk.dialog = Some(plan);
        s.run("worksave", std::future::pending());
        s.refresh_connection();
        s.stop_delivery(Some("another"));
        assert!(s.running("worksave") && observer.upgrade().is_some());
        s.stop_delivery(Some("room"));
        assert!(!s.running("worksave") && observer.upgrade().is_none());
    }

    #[test]
    fn schedule_scope_consistency() {
        let mut d = Desk::default();
        let job = |id: &str, who: &str, ch: &str, root: &str, at: i64| {
            WorkingPost{id:id.into(),channel_id:ch.into(),root_id:root.into(),scheduled_at:at,fields:serde_json::json!({"user_id":who,"props":{"priority":"important"},"repeat_type":"weekly","repeat_timezone":"UTC"}).as_object().unwrap().clone(),..Default::default()}
        };
        let a = job("p", "me", "d", "", 110);
        let mut x = job("e", "me", "d", "r", 60);
        x.processed_at = 500;
        x.error_code = "failed".into();
        let mut y = x.clone();
        y.error_code.clear();
        y.id = "z".into();
        let mut rows = vec![
            a.clone(),
            job("s", "other", "d", "", 50),
            job("f", "me", "g", "", 90),
            a.clone(),
            x,
            y,
        ];
        own_rows(&mut rows, "me");
        d.planned = rows;
        assert_eq!(
            d.queue("d", "").map(|v| v.id.as_str()).collect::<Vec<_>>(),
            ["e", "p"]
        );
        assert_eq!(d.queue("d", "r").count(), 1);
        assert_eq!(d.queue("g", "").count(), 1);
        let b = Plan::change(a.clone(), true, Operation::Save);
        assert!(same_job(&a, &b.post) && b.post.recurring());
        d.reset_queue();
        assert!(d.planned.is_empty());
    }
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
